use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use super::{hex_rgb, open_mouse, parse_rgb};
use crate::consts::REPORT_SIZE;
use crate::device::Device;
use crate::protocol::{at, base, Buf};

pub fn build_set_dpi_colors(profile: u8, colors: &[[u8; 3]]) -> Buf {
	let mut buf = base(0x02, 19, 0x02, 0x01);
	buf[6] = profile;
	for (i, c) in colors.iter().take((REPORT_SIZE - 7) / 3).enumerate() {
		buf[7 + i * 3..10 + i * 3].copy_from_slice(c);
	}
	buf
}

fn build_get_dpi_colors(profile: u8) -> Buf {
	let mut buf = base(0x02, 19, 0x02, 0x81);
	buf[6] = profile;
	buf
}

fn parse_dpi_colors(resp: &Buf, h: u8, n: usize) -> Vec<[u8; 3]> {
	let n = n.min((REPORT_SIZE + h as usize - 8) / 3);
	(0..n)
		.map(|i| {
			let k = 8 + i * 3;
			[at(resp, h, k), at(resp, h, k + 1), at(resp, h, k + 2)]
		})
		.collect()
}

pub fn parse_default_dpi_colors(s: &str) -> Vec<[u8; 3]> {
	s.split(';')
		.filter_map(|p| {
			let p = p.trim();
			let rgb = if p.len() == 8 { &p[2..] } else { p };
			parse_rgb(rgb).ok()
		})
		.collect()
}

pub fn merge_colors(given: &[[u8; 3]], current: &[[u8; 3]], n: usize) -> Vec<[u8; 3]> {
	(0..n)
		.map(|i| {
			given
				.get(i)
				.or_else(|| current.get(i))
				.copied()
				.unwrap_or([0, 0, 0])
		})
		.collect()
}

pub(crate) fn read_dpi_colors(dev: &Device, profile: u8, n: usize) -> Result<Vec<[u8; 3]>> {
	let resp = dev.query_delay(&build_get_dpi_colors(profile), 100)?;
	Ok(parse_dpi_colors(&resp, dev.h(), n))
}

#[derive(Args)]
pub struct DpiColorsArgs {
	#[arg(help = "Colours as RRGGBB, one per stage starting at stage 1")]
	pub colors: Vec<String>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
	#[arg(
		long,
		conflicts_with = "colors",
		help = "Restore the model's default colours"
	)]
	pub reset: bool,
}

#[derive(Serialize)]
struct ColorsOut {
	profile: u8,
	stage_count: usize,
	colors: Vec<String>,
}

pub fn run_dpi_colors(path: Option<&str>, json: bool, args: DpiColorsArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	let profile = dev.resolve_profile(args.profile)?;
	let n = dev.max_dpi_stages() as usize;
	let read = |dev: &Device| read_dpi_colors(dev, profile, n);
	let given: Vec<[u8; 3]> = if args.reset {
		let d = dev
			.model()
			.map(|m| parse_default_dpi_colors(&m.default_dpi_colors))
			.unwrap_or_default();
		if d.is_empty() {
			bail!("no default DPI colours known for this model");
		}
		d
	} else {
		args.colors
			.iter()
			.map(|c| parse_rgb(c))
			.collect::<Result<_>>()?
	};
	if given.len() > n {
		bail!("at most {n} colours (one per DPI stage)");
	}
	let changed = !given.is_empty();
	if changed {
		let current = read(&dev)?;
		let colors = merge_colors(&given, &current, n);
		dev.query(&build_set_dpi_colors(profile, &colors))?;
	}
	let colors = read(&dev)?;
	let (_, stages) = dev.dpi_stages(profile)?;
	let out = ColorsOut {
		profile,
		stage_count: stages.len(),
		colors: colors.iter().map(|c| hex_rgb(*c)).collect(),
	};
	crate::print_output(out, json, |o| {
		if changed {
			crate::out!("DPI stage colours updated (profile {}):", o.profile);
		} else {
			crate::out!("DPI stage colours (profile {}):", o.profile);
		}
		for (i, c) in o.colors.iter().enumerate() {
			let unused = if i >= o.stage_count { " (unused)" } else { "" };
			crate::out!("  Stage {}: {c}{unused}", i + 1);
		}
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;

	#[test]
	fn dpi_colors_match_hub() {
		let cols = [
			[1, 2, 3],
			[4, 5, 6],
			[7, 8, 9],
			[10, 11, 12],
			[13, 14, 15],
			[16, 17, 18],
		];
		let b = build_set_dpi_colors(2, &cols);
		assert_eq!(b[2..7], [2, 19, 2, 1, 2]);
		assert_eq!(b[7..25], (1..=18).collect::<Vec<u8>>()[..]);
		assert_eq!(b[25], 0);
		assert_eq!(build_get_dpi_colors(3)[2..8], [2, 19, 2, 0x81, 3, 0]);
		for h in [0u8, 1] {
			let pairs: Vec<(usize, u8)> = (0..18).map(|i| (8 + i, i as u8 + 1)).collect();
			let r = resp(h, &pairs);
			assert_eq!(parse_dpi_colors(&r, h, 6), cols.to_vec());
		}
	}

	#[test]
	fn dpi_color_helpers() {
		let d = parse_default_dpi_colors("ffff0000;ff0000ff;ff00ff00;ffff00ff;ffffff00;ffffffff");
		assert_eq!(d.len(), 6);
		assert_eq!(d[0], [0xff, 0, 0]);
		assert_eq!(d[1], [0, 0, 0xff]);
		assert_eq!(d[5], [0xff, 0xff, 0xff]);
		let m = merge_colors(&[[9, 9, 9]], &d, 6);
		assert_eq!(m[0], [9, 9, 9]);
		assert_eq!(m[1..], d[1..]);
		assert_eq!(parse_rgb("#FF8800").unwrap(), [0xff, 0x88, 0]);
		assert_eq!(parse_rgb("0x0a0b0c").unwrap(), [10, 11, 12]);
		assert!(parse_rgb("ff88").is_err());
		assert!(parse_rgb("gg0000").is_err());
	}
}
