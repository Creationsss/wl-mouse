use anyhow::{bail, Result};

use crate::consts::*;
use crate::device::Device;
use crate::protocol::is_unsupported;
use crate::types::*;
use crate::{parse_bool, print_output};

pub(crate) fn cmd_polling_rate(path: Option<&str>, rate: Option<u16>, json: bool) -> Result<()> {
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match rate {
		None => {
			let rate = dev.polling_rate(profile)?;
			print_output(serde_json::json!({ "polling_rate_hz": rate }), json, |_| {
				out!("{rate} Hz")
			})
		}
		Some(r) => {
			dev.check_polling_rate(r)?;
			dev.set_polling_rate(profile, r)?;
			print_output(serde_json::json!({ "polling_rate_hz": r }), json, |_| {
				out!("Polling rate set to {r} Hz")
			})
		}
	}
}

pub(crate) fn cmd_lod(
	path: Option<&str>,
	value: Option<f32>,
	precise: bool,
	json: bool,
) -> Result<()> {
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match value {
		None => {
			if precise {
				bail!("--precise needs a value");
			}
			let (lod, mode) = dev.lod(profile)?;
			let mode_name = lod_mode_name(mode);
			print_output(
				serde_json::json!({ "lod_mm": lod, "lod_mode": mode_name }),
				json,
				|_| match mode_name {
					Some(m) => out!("{lod}mm ({m})"),
					None => out!("{lod}mm"),
				},
			)
		}
		Some(v) => {
			let mode = dev.check_lod(v, precise)?;
			dev.set_lod(profile, v, mode)?;
			let mode_name = lod_mode_name(mode);
			print_output(
				serde_json::json!({ "lod_mm": v, "lod_mode": mode_name }),
				json,
				|_| out!("LOD set to {v}mm"),
			)
		}
	}
}

pub(crate) fn cmd_debounce(path: Option<&str>, ms: Option<u8>, json: bool) -> Result<()> {
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match ms {
		None => {
			let d = dev.debounce(profile)?;
			print_output(serde_json::json!({ "debounce_ms": d }), json, |_| {
				out!("{d}ms")
			})
		}
		Some(v) => {
			dev.set_debounce(profile, v)?;
			print_output(serde_json::json!({ "debounce_ms": v }), json, |_| {
				out!("Debounce set to {v}ms")
			})
		}
	}
}

pub(crate) fn cmd_toggle(
	path: Option<&str>,
	label: &str,
	key: &str,
	value: Option<String>,
	json: bool,
	getter: impl Fn(&Device, u8) -> Result<bool>,
	setter: impl Fn(&Device, u8, bool) -> Result<()>,
) -> Result<()> {
	let enabled = value.as_deref().map(parse_bool).transpose()?;
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match enabled {
		None => {
			let v = getter(&dev, profile)?;
			print_output(serde_json::json!({ key: v }), json, |_| {
				out!("{}", onoff(v))
			})
		}
		Some(enabled) => {
			setter(&dev, profile, enabled)?;
			print_output(serde_json::json!({ key: enabled }), json, |_| {
				out!("{label} set to {}", onoff(enabled))
			})
		}
	}
}

fn unsupported_hint(e: anyhow::Error, what: &str) -> anyhow::Error {
	if is_unsupported(&e) {
		anyhow::anyhow!("{what} is not supported by this firmware; try `wl-mouse update`")
	} else {
		e
	}
}

pub(crate) fn cmd_angle_tune(path: Option<&str>, value: Option<i8>, json: bool) -> Result<()> {
	if value.is_some_and(|v| !(-30..=30).contains(&v)) {
		bail!("angle tune must be -30 to 30");
	}
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match value {
		None => {
			let v = dev
				.angle_tune(profile)
				.map_err(|e| unsupported_hint(e, "Angle tune"))?;
			print_output(serde_json::json!({ "angle_tune": v }), json, |_| {
				out!("{v}")
			})
		}
		Some(v) => {
			dev.set_angle_tune(profile, v)
				.map_err(|e| unsupported_hint(e, "Angle tune"))?;
			print_output(serde_json::json!({ "angle_tune": v }), json, |_| {
				out!("Angle tune set to {v}")
			})
		}
	}
}

pub(crate) fn cmd_sleep_time(path: Option<&str>, minutes: Option<u16>, json: bool) -> Result<()> {
	if minutes.is_some_and(|m| m > 30) {
		bail!("invalid sleep time (valid: 0=off, 1-30 minutes)");
	}
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match minutes {
		None => {
			let val = normalize_sleep_time(dev.sleep_time(profile)?);
			print_output(
				serde_json::json!({ "sleep_time_seconds": val }),
				json,
				|_| out!("{}", sleep_label(val)),
			)
		}
		Some(0) => {
			dev.set_sleep_time(profile, SLEEP_MAX_VAL)?;
			print_output(serde_json::json!({ "sleep_time_seconds": 0 }), json, |_| {
				out!("Sleep disabled")
			})
		}
		Some(m) => {
			let secs = m * 60;
			dev.set_sleep_time(profile, secs)?;
			print_output(
				serde_json::json!({ "sleep_time_seconds": secs }),
				json,
				|_| out!("Sleep time set to {m}min"),
			)
		}
	}
}
