use anyhow::Result;

use crate::cli::ProfileAction;
use crate::device::Device;
use crate::types::*;
use crate::{extras, print_output};

pub(crate) fn print_stage_lines(prefix: &str, stages: &[DpiStage]) {
	for (i, stage) in stages.iter().enumerate() {
		let marker = if stage.active { " *" } else { "" };
		if stage.x == stage.y {
			out!("{prefix}{}: {}{}", i + 1, stage.x, marker);
		} else {
			out!("{prefix}{}: X={} Y={}{}", i + 1, stage.x, stage.y, marker);
		}
	}
}

pub(crate) fn cmd_profile(
	path: Option<&str>,
	id: Option<u8>,
	action: Option<ProfileAction>,
	json: bool,
) -> Result<()> {
	match action {
		Some(ProfileAction::Set { id }) => {
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			dev.check_profile(id)?;
			dev.set_active_profile(id)?;
			return print_output(serde_json::json!({ "active_profile": id }), json, |_| {
				out!("Active profile set to {id}")
			});
		}
		Some(ProfileAction::Name(a)) => return extras::run_profile_name(path, json, a),
		Some(ProfileAction::Reset(a)) => return extras::run_profile_reset(path, json, a),
		None => {}
	}

	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.resolve_profile(id)?;

	let rate = dev.polling_rate(profile).ok();
	let (active_stage, stages) = dev.dpi_stages(profile)?;
	let dpi_override = if dev.has_dpi_special() {
		dev.dpi_special(profile).ok().flatten()
	} else {
		None
	};
	let lod = dev.lod(profile).ok();
	let debounce = dev.debounce(profile).ok();
	let snap = dev.angle_snap(profile).ok();
	let sync = dev.motion_sync(profile).ok();
	let tune = if dev.model().is_none_or(|m| m.angle_tune()) {
		dev.angle_tune(profile).ok()
	} else {
		None
	};
	let ripple = dev.ripple_control(profile).ok();
	let hyper = dev.hyper_mode(profile).ok();
	let turbo = dev.turbo_mode(profile).ok();
	let sleep = dev.sleep_time(profile).ok();

	let info = ProfileInfo {
		id: profile,
		polling_rate_hz: rate,
		dpi_stages: dpi_stages_from_raw(active_stage, &stages),
		dpi_override,
		lod_mm: lod.map(|l| l.0),
		lod_mode: lod.and_then(|l| lod_mode_name(l.1)),
		debounce_ms: debounce,
		angle_snap: snap,
		motion_sync: sync,
		angle_tune: tune,
		ripple_control: ripple,
		high_speed: hyper,
		turbo,
		sleep_time_seconds: sleep.map(normalize_sleep_time),
	};

	print_output(info, json, |info| {
		out!("Profile {}:", info.id);
		if let Some(r) = info.polling_rate_hz {
			out!("  Polling rate:  {r} Hz");
		}
		out!("  DPI stages:");
		print_stage_lines("    ", &info.dpi_stages);
		if let Some((x, y)) = info.dpi_override {
			out!("  DPI override:  X={x} Y={y}");
		}
		if let Some(l) = info.lod_mm {
			match info.lod_mode {
				Some(m) => out!("  LOD:           {l}mm ({m})"),
				None => out!("  LOD:           {l}mm"),
			}
		}
		if let Some(d) = info.debounce_ms {
			out!("  Debounce:      {d}ms");
		}
		if let Some(v) = info.angle_snap {
			out!("  Angle snap:    {}", onoff(v));
		}
		if let Some(v) = info.motion_sync {
			out!("  Motion sync:   {}", onoff(v));
		}
		if let Some(v) = info.angle_tune {
			out!("  Angle tune:    {v}");
		}
		if let Some(v) = info.ripple_control {
			out!("  Ripple ctrl:   {}", onoff(v));
		}
		if let Some(v) = info.high_speed {
			out!("  High-speed:    {}", onoff(v));
		}
		if let Some(v) = info.turbo {
			out!("  Turbo:         {}", onoff(v));
		}
		if let Some(sleep) = info.sleep_time_seconds {
			out!("  Sleep time:    {}", sleep_label(sleep));
		}
	})
}
