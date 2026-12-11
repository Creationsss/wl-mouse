use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use super::toggle::{get_toggle, set_toggle, DPI_XY};
use super::{gate, open_mouse};
use crate::consts::REPORT_SIZE;
use crate::device::Device;
use crate::models::Model;
use crate::protocol::{at, at_u16, build_get_dpi_stages, Buf};
use crate::types::onoff;

#[derive(Serialize)]
struct StagesOut {
	profile: u8,
	xy: Option<bool>,
	stages: Vec<crate::types::DpiStage>,
}

fn print_stages(stages: &[crate::types::DpiStage]) {
	for (i, s) in stages.iter().enumerate() {
		let marker = if s.active { " *" } else { "" };
		if s.x == s.y {
			crate::out!("  Stage {}: {}{}", i + 1, s.x, marker);
		} else {
			crate::out!("  Stage {}: X={} Y={}{}", i + 1, s.x, s.y, marker);
		}
	}
}

#[derive(Args)]
pub struct DpiXyArgs {
	#[arg(help = "Enable/disable separate X/Y DPI (on/off)")]
	pub value: Option<String>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

fn xy_off_stages(stages: &[(u16, u16)]) -> Vec<(u16, u16)> {
	stages.iter().map(|&(x, _)| (x, x)).collect()
}

pub(crate) fn set_dpi_xy(dev: &Device, profile: u8, on: bool) -> Result<()> {
	let (_, stages) = dev.dpi_stages(profile)?;
	set_toggle(dev, DPI_XY, profile, on)?;
	if !stages.is_empty() {
		let new = if on { stages } else { xy_off_stages(&stages) };
		dev.set_dpi_stages(profile, &new)?;
	}
	Ok(())
}

pub fn run_dpi_xy(path: Option<&str>, json: bool, args: DpiXyArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	gate(&dev, Model::dpi_xy, "separate X/Y DPI", false)?;
	let profile = dev.resolve_profile(args.profile)?;
	let set = args.value.as_deref().map(crate::parse_bool).transpose()?;
	if let Some(on) = set {
		set_dpi_xy(&dev, profile, on)?;
	}
	let xy = get_toggle(&dev, DPI_XY, profile)?;
	let (active, stages) = dev.dpi_stages(profile)?;
	let out = StagesOut {
		profile,
		xy: Some(xy),
		stages: crate::types::dpi_stages_from_raw(active, &stages),
	};
	crate::print_output(out, json, |o| {
		if set.is_some() {
			crate::out!(
				"Separate X/Y DPI set to {} (profile {})",
				onoff(xy),
				o.profile
			);
		} else {
			crate::out!("Separate X/Y DPI: {} (profile {})", onoff(xy), o.profile);
		}
		print_stages(&o.stages);
	})
}

const DEFAULT_STAGE_DPI: [u16; 5] = [400, 800, 1600, 3200, 6400];

pub fn snap_dpi(v: u16, limits: (u16, u16, u16)) -> u16 {
	let (min, max, step) = limits;
	let step = step.max(1);
	let v = v.clamp(min, max);
	let v = v - v % step;
	if v < min {
		v + step
	} else {
		v
	}
}

pub fn default_stage_dpi(index: usize, limits: (u16, u16, u16)) -> u16 {
	let v = DEFAULT_STAGE_DPI.get(index).copied().unwrap_or(limits.1);
	snap_dpi(v, limits)
}

fn dpi_valid(v: u16, limits: (u16, u16, u16)) -> bool {
	let (min, max, step) = limits;
	v >= min && v <= max && v.is_multiple_of(step.max(1))
}

fn stages_for_count(resp: &Buf, h: u8, new: u8, limits: (u16, u16, u16)) -> Vec<(u16, u16)> {
	let count = at(resp, h, 8);
	let slots = (REPORT_SIZE + h as usize - 9) / 4;
	(0..(new as usize).min(slots))
		.map(|i| {
			let k = 9 + i * 4;
			let x = at_u16(resp, h, k);
			let y = at_u16(resp, h, k + 2);
			let grow_default = count < new && x == 0;
			if grow_default || !dpi_valid(x, limits) {
				let d = default_stage_dpi(i, limits);
				(d, d)
			} else if !dpi_valid(y, limits) {
				(x, x)
			} else {
				(x, y)
			}
		})
		.collect()
}

#[derive(Args)]
pub struct DpiStagesArgs {
	#[arg(help = "Number of DPI stages")]
	pub count: Option<u8>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

pub fn run_dpi_stages(path: Option<&str>, json: bool, args: DpiStagesArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	let profile = dev.resolve_profile(args.profile)?;
	if let Some(n) = args.count {
		let max = dev.max_dpi_stages();
		if !(1..=max).contains(&n) {
			bail!("DPI stage count must be 1-{max}");
		}
		let (active, _) = dev.dpi_stages(profile)?;
		dev.set_active_dpi(profile, active.clamp(1, n))?;
		let resp = dev.query(&build_get_dpi_stages(profile, max))?;
		let stages = stages_for_count(&resp, dev.h(), n, dev.dpi_limits());
		dev.set_dpi_stages(profile, &stages)?;
	}
	let (active, stages) = dev.dpi_stages(profile)?;
	let out = StagesOut {
		profile,
		xy: None,
		stages: crate::types::dpi_stages_from_raw(active, &stages),
	};
	crate::print_output(out, json, |o| {
		if args.count.is_some() {
			crate::out!(
				"Profile {} now has {} DPI stages:",
				o.profile,
				o.stages.len()
			);
		} else {
			crate::out!("Profile {}: {} DPI stages", o.profile, o.stages.len());
		}
		print_stages(&o.stages);
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;

	#[test]
	fn stage_count_growth_and_shrink() {
		let limits = (50, 26000, 50);
		for h in [0u8, 1] {
			let mut bytes = vec![(8usize, 2u8)];
			for (i, (x, y)) in [(1000u16, 1200u16), (2000, 2000)].iter().enumerate() {
				let k = 9 + i * 4;
				bytes.push((k, (x >> 8) as u8));
				bytes.push((k + 1, *x as u8));
				bytes.push((k + 2, (y >> 8) as u8));
				bytes.push((k + 3, *y as u8));
			}
			let r = resp(h, &bytes);
			assert_eq!(
				stages_for_count(&r, h, 6, limits),
				vec![
					(1000, 1200),
					(2000, 2000),
					(1600, 1600),
					(3200, 3200),
					(6400, 6400),
					(26000, 26000)
				]
			);
			assert_eq!(stages_for_count(&r, h, 1, limits), vec![(1000, 1200)]);
		}
	}

	#[test]
	fn stage_defaults_clamp() {
		assert_eq!(default_stage_dpi(5, (50, 30000, 50)), 30000);
		assert_eq!(default_stage_dpi(4, (50, 5000, 50)), 5000);
		assert_eq!(default_stage_dpi(0, (50, 50000, 1)), 400);
		assert_eq!(snap_dpi(1234, (50, 30000, 50)), 1200);
		assert_eq!(snap_dpi(10, (50, 30000, 50)), 50);
		assert_eq!(xy_off_stages(&[(800, 1600)]), vec![(800, 800)]);
	}
}
