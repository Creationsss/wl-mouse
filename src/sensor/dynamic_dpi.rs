use anyhow::{bail, Context, Result};
use clap::Args;
use serde::Serialize;

use super::{require_flag, DEV};
use crate::device::Device;
use crate::protocol::{at, at_u16, base, Buf};

pub const ADAPTIVE_MAX_POINTS: usize = 5;
pub const ADAPTIVE_SPEED_MAX: u16 = 250;
pub const ADAPTIVE_RATIO_MIN: u16 = 10;
pub const ADAPTIVE_RATIO_MAX: u16 = 800;
pub const ADAPTIVE_RESET: [(u16, u16); 3] = [(0, 100), (20, 100), (40, 100)];

fn build_get_adaptive(profile: u8) -> Buf {
	let mut b = base(DEV, 9, 0x01, 0x9A);
	b[6] = profile;
	b
}

pub fn build_set_adaptive(profile: u8, enabled: bool, points: &[(u16, u16)]) -> Buf {
	let n = points.len().min(ADAPTIVE_MAX_POINTS);
	let mut b = base(DEV, (4 + 4 * n) as u8, 0x01, 0x1A);
	b[6] = profile;
	b[7] = enabled as u8;
	b[8] = 0;
	b[9] = n as u8;
	for (i, &(speed, ratio)) in points.iter().take(n).enumerate() {
		let o = 10 + i * 4;
		b[o] = (speed >> 8) as u8;
		b[o + 1] = speed as u8;
		b[o + 2] = (ratio >> 8) as u8;
		b[o + 3] = ratio as u8;
	}
	b
}

fn parse_adaptive(resp: &Buf, h: u8) -> (bool, Vec<(u16, u16)>) {
	let enabled = at(resp, h, 8) == 1;
	let n = (at(resp, h, 12) as usize).min(ADAPTIVE_MAX_POINTS);
	let points = (0..n)
		.map(|i| (at_u16(resp, h, 13 + i * 4), at_u16(resp, h, 15 + i * 4)))
		.collect();
	(enabled, points)
}

fn build_get_adaptive_preview() -> Buf {
	build_get_adaptive(0)
}

fn build_set_adaptive_preview(enabled: bool) -> Buf {
	let mut b = base(DEV, 9, 0x01, 0x1A);
	b[6] = 0;
	b[7] = enabled as u8;
	b[8] = 100;
	b
}

fn parse_adaptive_preview(resp: &Buf, h: u8) -> bool {
	at(resp, h, 7 + h as usize) == 1
}

fn parse_point(s: &str) -> Result<(u16, u16)> {
	let (sp, ra) = s
		.split_once(':')
		.with_context(|| format!("point '{s}' must be SPEED:RATIO, e.g. 20:1.5"))?;
	let speed: u16 = sp
		.trim()
		.parse()
		.with_context(|| format!("invalid speed '{sp}'"))?;
	let ratio: f64 = ra
		.trim()
		.parse()
		.with_context(|| format!("invalid ratio '{ra}'"))?;
	if !ratio.is_finite() || ratio < 0.0 {
		bail!("invalid ratio '{ra}'");
	}
	let raw = (ratio * 100.0).round();
	if raw > u16::MAX as f64 {
		bail!("ratio '{ra}' out of range");
	}
	Ok((speed, raw as u16))
}

pub fn check_points(points: &[(u16, u16)]) -> Result<()> {
	if points.is_empty() || points.len() > ADAPTIVE_MAX_POINTS {
		bail!("the curve needs 1-{ADAPTIVE_MAX_POINTS} points");
	}
	let mut prev: Option<u16> = None;
	for &(speed, ratio) in points {
		if speed > ADAPTIVE_SPEED_MAX {
			bail!("speed must be 0-{ADAPTIVE_SPEED_MAX}, got {speed}");
		}
		if !(ADAPTIVE_RATIO_MIN..=ADAPTIVE_RATIO_MAX).contains(&ratio) {
			bail!(
				"ratio must be {:.2}-{:.2}, got {:.2}",
				ADAPTIVE_RATIO_MIN as f64 / 100.0,
				ADAPTIVE_RATIO_MAX as f64 / 100.0,
				ratio as f64 / 100.0
			);
		}
		if let Some(p) = prev {
			if speed <= p {
				bail!("speeds must be strictly increasing ({speed} after {p})");
			}
		}
		prev = Some(speed);
	}
	Ok(())
}

pub(crate) fn read_dynamic(dev: &Device, profile: u8) -> Result<(bool, Vec<(u16, u16)>)> {
	Ok(parse_adaptive(
		&dev.query(&build_get_adaptive(profile))?,
		dev.h(),
	))
}

pub(crate) fn write_dynamic(
	dev: &Device,
	profile: u8,
	enabled: bool,
	points: &[(u16, u16)],
) -> Result<()> {
	check_points(points)?;
	dev.query(&build_set_adaptive(profile, enabled, points))?;
	Ok(())
}

pub(crate) fn read_preview(dev: &Device) -> Result<bool> {
	Ok(parse_adaptive_preview(
		&dev.query(&build_get_adaptive_preview())?,
		dev.h(),
	))
}

pub(crate) fn write_preview(dev: &Device, on: bool) -> Result<()> {
	dev.query(&build_set_adaptive_preview(on))?;
	Ok(())
}

#[derive(Args)]
pub struct DynamicDpiArgs {
	#[arg(help = "on, off or preview (omit to show current)")]
	pub state: Option<String>,
	#[arg(
		help = "on/off for 'preview' (the mouse reports its current speed and ratio, shown by 'watch')"
	)]
	pub value: Option<String>,
	#[arg(
		long = "point",
		value_name = "SPEED:RATIO",
		help = "Curve point, repeat 1-5 times (speed 0-250 increasing, ratio 0.10-8.00)"
	)]
	pub points: Vec<String>,
	#[arg(long, help = "Reset the curve to the default (0:1.0, 20:1.0, 40:1.0)")]
	pub reset: bool,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

#[derive(Serialize)]
struct PointOut {
	speed: u16,
	ratio: f64,
}

#[derive(Serialize)]
struct DynamicOut {
	profile: u8,
	enabled: bool,
	points: Vec<PointOut>,
	#[serde(skip_serializing_if = "Option::is_none")]
	preview: Option<bool>,
}

fn points_out(points: &[(u16, u16)]) -> Vec<PointOut> {
	points
		.iter()
		.map(|&(speed, r)| PointOut {
			speed,
			ratio: r as f64 / 100.0,
		})
		.collect()
}

pub fn run_dynamic_dpi(path: Option<&str>, json: bool, args: DynamicDpiArgs) -> Result<()> {
	if args.state.as_deref().map(str::to_lowercase).as_deref() == Some("preview") {
		if args.reset || !args.points.is_empty() {
			bail!("'preview' cannot be combined with --point/--reset");
		}
		return run_preview(path, json, args.value.as_deref());
	}
	if let Some(v) = args.value {
		bail!("unexpected argument '{v}'");
	}
	if args.reset && !args.points.is_empty() {
		bail!("--reset cannot be combined with --point");
	}
	let enable = args.state.as_deref().map(crate::parse_bool).transpose()?;
	let new_points = if args.reset {
		Some(ADAPTIVE_RESET.to_vec())
	} else if !args.points.is_empty() {
		let p = args
			.points
			.iter()
			.map(|s| parse_point(s))
			.collect::<Result<Vec<_>>>()?;
		check_points(&p)?;
		Some(p)
	} else {
		None
	};

	let dev = Device::open(path)?;
	require_flag(&dev, |m| m.dynamic_dpi(), "dynamic DPI")?;
	dev.require_mouse()?;
	let profile = dev.resolve_profile(args.profile)?;
	let (cur_en, cur_points) = read_dynamic(&dev, profile)?;
	let changed = enable.is_some() || new_points.is_some();
	let (enabled, points) = if changed {
		let enabled = enable.unwrap_or(cur_en);
		let points = match new_points {
			Some(p) => p,
			None if check_points(&cur_points).is_ok() => cur_points,
			None => ADAPTIVE_RESET.to_vec(),
		};
		write_dynamic(&dev, profile, enabled, &points)?;
		(enabled, points)
	} else {
		(cur_en, cur_points)
	};
	let preview = if changed {
		None
	} else {
		read_preview(&dev).ok()
	};
	let out = DynamicOut {
		profile,
		enabled,
		points: points_out(&points),
		preview,
	};
	crate::print_output(out, json, |o| {
		let state = if o.enabled { "on" } else { "off" };
		if changed {
			crate::out!("Dynamic DPI set to {state}");
		} else {
			crate::out!("{state}");
		}
		for (i, p) in o.points.iter().enumerate() {
			crate::out!("  P{}: speed {} -> x{:.2}", i + 1, p.speed, p.ratio);
		}
		if let Some(pv) = o.preview {
			crate::out!("  live preview: {}", if pv { "on" } else { "off" });
		}
	})
}

fn run_preview(path: Option<&str>, json: bool, value: Option<&str>) -> Result<()> {
	let enable = value.map(crate::parse_bool).transpose()?;
	let dev = Device::open(path)?;
	require_flag(&dev, |m| m.dynamic_dpi(), "dynamic DPI")?;
	dev.require_mouse()?;
	let on = match enable {
		Some(v) => {
			write_preview(&dev, v)?;
			v
		}
		None => read_preview(&dev)?,
	};
	crate::print_output(serde_json::json!({ "preview": on }), json, |_| {
		let s = if on { "on" } else { "off" };
		if enable.is_some() {
			crate::out!("Dynamic DPI live preview set to {s}");
		} else {
			crate::out!("{s}");
		}
	})
}

#[cfg(test)]
mod tests {
	use super::super::resp;
	use super::*;

	#[test]
	fn adaptive_set_bytes() {
		let b = build_set_adaptive(1, true, &[(0, 100), (20, 150), (250, 800)]);
		assert_eq!(
			&b[..23],
			&[
				0, 0, 2, 16, 1, 0x1A, 1, 1, 0, 3, 0, 0, 0, 100, 0, 20, 0, 150, 0, 250, 0x03, 0x20,
				0
			]
		);
		let one = build_set_adaptive(2, false, &[(5, 10)]);
		assert_eq!(
			&one[..15],
			&[0, 0, 2, 8, 1, 0x1A, 2, 0, 0, 1, 0, 5, 0, 10, 0]
		);
	}

	#[test]
	fn adaptive_get_bytes_and_parse() {
		let g = build_get_adaptive(2);
		assert_eq!(&g[..8], &[0, 0, 2, 9, 1, 0x9A, 2, 0]);
		let r = resp(&[
			(8, 1),
			(12, 2),
			(13, 0),
			(14, 10),
			(15, 0),
			(16, 120),
			(17, 0),
			(18, 40),
			(19, 0x01),
			(20, 0x2C),
		]);
		assert_eq!(parse_adaptive(&r, 1), (true, vec![(10, 120), (40, 300)]));
	}

	#[test]
	fn adaptive_preview_bytes() {
		let b = build_set_adaptive_preview(true);
		assert_eq!(&b[..10], &[0, 0, 2, 9, 1, 0x1A, 0, 1, 100, 0]);
		let g = build_get_adaptive_preview();
		assert_eq!(&g[..8], &[0, 0, 2, 9, 1, 0x9A, 0, 0]);
		let mut r = [0u8; 64];
		r[7] = 1;
		assert!(parse_adaptive_preview(&r, 1));
	}

	#[test]
	fn points_parse_and_validate() {
		assert_eq!(parse_point("20:1.5").unwrap(), (20, 150));
		assert_eq!(parse_point("0:0.29").unwrap(), (0, 29));
		assert!(parse_point("20").is_err());
		assert!(parse_point("x:1").is_err());
		assert!(check_points(&[(0, 100), (20, 100), (40, 100)]).is_ok());
		assert!(check_points(&[(0, 100), (0, 100)]).is_err());
		assert!(check_points(&[(251, 100)]).is_err());
		assert!(check_points(&[(0, 9)]).is_err());
		assert!(check_points(&[(0, 801)]).is_err());
		assert!(check_points(&[]).is_err());
		assert!(
			check_points(&[(0, 100), (1, 100), (2, 100), (3, 100), (4, 100), (5, 100)]).is_err()
		);
	}
}
