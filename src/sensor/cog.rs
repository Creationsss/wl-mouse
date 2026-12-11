use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use super::{open_sensor, DEV};
use crate::device::Device;
use crate::protocol::{at, base, Buf};

pub const COG_RANGE: i8 = 5;

fn build_get_cog(profile: u8) -> Buf {
	let mut b = base(DEV, 3, 0x01, 0x95);
	b[6] = profile;
	b
}

pub fn build_set_cog(profile: u8, x: i8, y: i8) -> Buf {
	let mut b = base(DEV, 3, 0x01, 0x15);
	b[6] = profile;
	b[7] = y as u8;
	b[8] = x as u8;
	b
}

fn parse_cog(resp: &Buf, h: u8) -> (i8, i8) {
	(at(resp, h, 9) as i8, at(resp, h, 8) as i8)
}

pub fn check_cog(v: i8, axis: &str) -> Result<()> {
	if !(-COG_RANGE..=COG_RANGE).contains(&v) {
		bail!("{axis} must be between -{COG_RANGE} and {COG_RANGE}");
	}
	Ok(())
}

pub(crate) fn read_cog(dev: &Device, profile: u8) -> Result<(i8, i8)> {
	Ok(parse_cog(&dev.query(&build_get_cog(profile))?, dev.h()))
}

pub(crate) fn write_cog(dev: &Device, profile: u8, x: i8, y: i8) -> Result<()> {
	dev.query(&build_set_cog(profile, x, y))?;
	Ok(())
}

#[derive(Args)]
pub struct CogArgs {
	#[arg(
		short,
		long,
		allow_hyphen_values = true,
		help = "Horizontal offset (-5 to 5)"
	)]
	pub x: Option<i8>,
	#[arg(
		short,
		long,
		allow_hyphen_values = true,
		help = "Vertical offset (-5 to 5)"
	)]
	pub y: Option<i8>,
	#[arg(long, help = "Reset to the centre (0, 0)")]
	pub reset: bool,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

#[derive(Serialize)]
struct CogOut {
	profile: u8,
	x: i8,
	y: i8,
}

pub fn run_cog(path: Option<&str>, json: bool, args: CogArgs) -> Result<()> {
	if args.reset && (args.x.is_some() || args.y.is_some()) {
		bail!("--reset cannot be combined with --x/--y");
	}
	if let Some(x) = args.x {
		check_cog(x, "x")?;
	}
	if let Some(y) = args.y {
		check_cog(y, "y")?;
	}
	let (dev, profile) = open_sensor(path, args.profile, "sensor position")?;
	let changed = args.reset || args.x.is_some() || args.y.is_some();
	let (x, y) = if args.reset {
		(0, 0)
	} else {
		let (cx, cy) = read_cog(&dev, profile)?;
		(args.x.unwrap_or(cx), args.y.unwrap_or(cy))
	};
	if changed {
		write_cog(&dev, profile, x, y)?;
	}
	crate::print_output(CogOut { profile, x, y }, json, |o| {
		if changed {
			crate::out!("Sensor position set to x={} y={}", o.x, o.y);
		} else {
			crate::out!("x={} y={}", o.x, o.y);
		}
	})
}

#[cfg(test)]
mod tests {
	use super::super::resp;
	use super::*;

	#[test]
	fn cog_bytes_and_parse() {
		let b = build_set_cog(1, -3, 4);
		assert_eq!(&b[..10], &[0, 0, 2, 3, 1, 0x15, 1, 4, 0xFD, 0]);
		let g = build_get_cog(3);
		assert_eq!(&g[..8], &[0, 0, 2, 3, 1, 0x95, 3, 0]);
		let r = resp(&[(8, 0xFB), (9, 2)]);
		assert_eq!(parse_cog(&r, 1), (2, -5));
	}
}
