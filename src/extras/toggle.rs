use anyhow::{bail, Result};
use clap::Args;

use super::{gate, new_protocol, open_mouse};
use crate::device::Device;
use crate::models::Model;
use crate::protocol::{at, base, Buf};
use crate::types::onoff;

pub fn build_toggle_get(page: u8, cmd: u8, profile: u8, new_proto: bool) -> Buf {
	let mut buf = base(0x02, 0x02, page, cmd | 0x80);
	buf[6] = if new_proto { profile } else { 0 };
	buf
}

pub fn build_toggle_set(page: u8, cmd: u8, profile: u8, on: bool, new_proto: bool) -> Buf {
	let mut buf = base(0x02, 0x02, page, cmd);
	if new_proto {
		buf[6] = profile;
		buf[7] = u8::from(on);
	} else {
		buf[6] = u8::from(on);
	}
	buf
}

pub fn parse_toggle(resp: &Buf, h: u8, new_proto: bool) -> bool {
	at(resp, h, if new_proto { 8 } else { 7 }) == 1
}

pub const COMBINE: (u8, u8) = (0x03, 0x01);
pub const DPI_INDICATOR: (u8, u8) = (0x02, 0x04);
pub const DPI_XY: (u8, u8) = (0x01, 0x0D);

pub(crate) fn get_toggle(dev: &Device, which: (u8, u8), profile: u8) -> Result<bool> {
	let np = new_protocol(dev);
	let resp = dev.query(&build_toggle_get(which.0, which.1, profile, np))?;
	Ok(parse_toggle(&resp, dev.h(), np))
}

pub(crate) fn set_toggle(dev: &Device, which: (u8, u8), profile: u8, on: bool) -> Result<()> {
	let np = new_protocol(dev);
	dev.query(&build_toggle_set(which.0, which.1, profile, on, np))?;
	Ok(())
}

fn run_toggle(
	dev: &Device,
	json: bool,
	which: (u8, u8),
	profile: u8,
	value: Option<&str>,
	key: &str,
	label: &str,
) -> Result<()> {
	let set = value.map(crate::parse_bool).transpose()?;
	if let Some(v) = set {
		set_toggle(dev, which, profile, v)?;
	}
	let state = get_toggle(dev, which, profile)?;
	let mut obj = serde_json::Map::new();
	obj.insert("profile".into(), profile.into());
	obj.insert(key.into(), state.into());
	crate::print_output(serde_json::Value::Object(obj), json, |_| {
		if set.is_some() {
			crate::out!("{label} set to {} (profile {profile})", onoff(state));
		} else {
			crate::out!("{label}: {} (profile {profile})", onoff(state));
		}
	})
}

#[derive(Args)]
pub struct ButtonCombineArgs {
	#[arg(help = "Enable/disable (on/off)")]
	pub value: Option<String>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
}

pub fn run_button_combine(path: Option<&str>, json: bool, args: ButtonCombineArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	gate(&dev, Model::combine_key, "button combinations", false)?;
	let profile = dev.resolve_profile(args.profile)?;
	run_toggle(
		&dev,
		json,
		COMBINE,
		profile,
		args.value.as_deref(),
		"button_combine",
		"Button combinations",
	)
}

#[derive(Args)]
pub struct DpiIndicatorArgs {
	#[arg(help = "Enable/disable (on/off)")]
	pub value: Option<String>,
	#[arg(short, long, help = "Profile (default: active)")]
	pub profile: Option<u8>,
	#[arg(long, help = "Use even if the hub does not enable it for this model")]
	pub force: bool,
}

pub fn run_dpi_indicator(path: Option<&str>, json: bool, args: DpiIndicatorArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	if let Err(e) = gate(&dev, Model::dpi_indicator, "the DPI indicator", args.force) {
		bail!("{e} (use --force to try anyway)");
	}
	let profile = dev.resolve_profile(args.profile)?;
	run_toggle(
		&dev,
		json,
		DPI_INDICATOR,
		profile,
		args.value.as_deref(),
		"dpi_indicator",
		"DPI indicator",
	)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;

	#[test]
	fn toggles_match_hub() {
		let (p, c) = DPI_INDICATOR;
		assert_eq!(
			build_toggle_set(p, c, 2, true, true)[2..8],
			[2, 2, 2, 4, 2, 1]
		);
		assert_eq!(
			build_toggle_set(p, c, 2, true, false)[2..8],
			[2, 2, 2, 4, 1, 0]
		);
		assert_eq!(build_toggle_get(p, c, 3, true)[2..8], [2, 2, 2, 0x84, 3, 0]);
		assert_eq!(
			build_toggle_get(p, c, 3, false)[2..8],
			[2, 2, 2, 0x84, 0, 0]
		);
		let (p, c) = COMBINE;
		assert_eq!(
			build_toggle_set(p, c, 1, false, true)[2..8],
			[2, 2, 3, 1, 1, 0]
		);
		assert_eq!(build_toggle_get(p, c, 1, true)[2..8], [2, 2, 3, 0x81, 1, 0]);
		let (p, c) = DPI_XY;
		assert_eq!(
			build_toggle_set(p, c, 1, true, true)[2..8],
			[2, 2, 1, 0x0D, 1, 1]
		);
		assert_eq!(build_toggle_get(p, c, 1, true)[2..8], [2, 2, 1, 0x8D, 1, 0]);
		for h in [0u8, 1] {
			assert!(parse_toggle(&resp(h, &[(8, 1)]), h, true));
			assert!(!parse_toggle(&resp(h, &[(8, 2)]), h, true));
			assert!(parse_toggle(&resp(h, &[(7, 1)]), h, false));
		}
	}
}
