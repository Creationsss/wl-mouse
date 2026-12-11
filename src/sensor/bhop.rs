use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use super::{open_sensor, DEV};
use crate::device::Device;
use crate::protocol::{at, at_u16, base, Buf};

pub const BHOP_WINDOW_MAX: u16 = 1000;
pub const BHOP_WINDOW_STEP: u16 = 10;
pub const BHOP_WINDOW_DEFAULT: u16 = 10;

fn build_get_bhop(profile: u8) -> Buf {
	let mut b = base(DEV, 5, 0x00, 0xA4);
	b[6] = profile;
	b
}

pub fn build_set_bhop(profile: u8, dir: u8, window_ms: u16) -> Buf {
	let mut b = base(DEV, 5, 0x00, 0x24);
	b[6] = profile;
	b[7] = dir;
	b[8] = 0;
	b[9] = (window_ms >> 8) as u8;
	b[10] = window_ms as u8;
	b
}

fn parse_bhop(resp: &Buf, h: u8) -> (u8, u16) {
	(at(resp, h, 8), at_u16(resp, h, 10))
}

fn bhop_dir_name(dir: u8) -> &'static str {
	match dir {
		0 => "off",
		1 => "both",
		2 => "up",
		3 => "down",
		_ => "unknown",
	}
}

pub fn parse_bhop_dir(s: &str) -> Result<u8> {
	Ok(match s.to_lowercase().as_str() {
		"off" | "0" | "false" | "disable" => 0,
		"both" | "on" | "1" | "true" | "enable" => 1,
		"up" | "2" => 2,
		"down" | "3" => 3,
		_ => bail!("expected off, both, up or down, got '{s}'"),
	})
}

pub fn check_bhop_window(ms: u16) -> Result<()> {
	if ms > BHOP_WINDOW_MAX || !ms.is_multiple_of(BHOP_WINDOW_STEP) {
		bail!("window must be 0-{BHOP_WINDOW_MAX} ms in steps of {BHOP_WINDOW_STEP}");
	}
	Ok(())
}

pub(crate) fn read_bhop(dev: &Device, profile: u8) -> Result<(u8, u16)> {
	Ok(parse_bhop(&dev.query(&build_get_bhop(profile))?, dev.h()))
}

pub(crate) fn write_bhop(dev: &Device, profile: u8, dir: u8, window_ms: u16) -> Result<()> {
	dev.query(&build_set_bhop(profile, dir, window_ms))?;
	Ok(())
}

#[derive(Args)]
pub struct BhopArgs {
	#[arg(help = "Filter direction: off, both, up or down (omit to show current)")]
	pub mode: Option<String>,
	#[arg(short, long, help = "Filter window in ms (0-1000, step 10)")]
	pub window: Option<u16>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

#[derive(Serialize)]
struct BhopOut {
	profile: u8,
	bhop: &'static str,
	direction: u8,
	window_ms: u16,
}

pub fn run_bhop(path: Option<&str>, json: bool, args: BhopArgs) -> Result<()> {
	let dir = args.mode.as_deref().map(parse_bhop_dir).transpose()?;
	if let Some(w) = args.window {
		check_bhop_window(w)?;
	}
	let (dev, profile) = open_sensor(path, args.profile, "BHop wheel")?;
	let (cur_dir, cur_win) = read_bhop(&dev, profile)?;
	let changed = dir.is_some() || args.window.is_some();
	let (dir, win) = if changed {
		let dir = dir.unwrap_or(cur_dir);
		let win = args.window.unwrap_or(if cur_win > BHOP_WINDOW_MAX {
			BHOP_WINDOW_DEFAULT
		} else {
			cur_win
		});
		write_bhop(&dev, profile, dir, win)?;
		(dir, win)
	} else {
		(cur_dir, cur_win)
	};
	let out = BhopOut {
		profile,
		bhop: bhop_dir_name(dir),
		direction: dir,
		window_ms: win,
	};
	crate::print_output(out, json, |o| {
		if changed {
			crate::out!("BHop set to {} (window {} ms)", o.bhop, o.window_ms);
		} else {
			crate::out!("{} (window {} ms)", o.bhop, o.window_ms);
		}
	})
}

#[cfg(test)]
mod tests {
	use super::super::resp;
	use super::*;

	#[test]
	fn bhop_set_bytes() {
		let b = build_set_bhop(2, 3, 500);
		assert_eq!(&b[..12], &[0, 0, 2, 5, 0, 0x24, 2, 3, 0, 0x01, 0xF4, 0]);
		assert!(b[12..].iter().all(|&x| x == 0));
	}

	#[test]
	fn bhop_get_bytes_and_parse() {
		let b = build_get_bhop(1);
		assert_eq!(&b[..8], &[0, 0, 2, 5, 0, 0xA4, 1, 0]);
		let r = resp(&[(8, 2), (10, 0x03), (11, 0xE8)]);
		assert_eq!(parse_bhop(&r, 1), (2, 1000));
	}
}
