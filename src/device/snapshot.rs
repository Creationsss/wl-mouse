use anyhow::{bail, Result};
use serde::Serialize;

use super::*;

#[derive(Clone, Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct ProfileSnapshot {
	pub profile: u8,
	pub polling_rate: Option<u16>,
	pub dpi: Option<(u8, Vec<(u16, u16)>)>,
	pub lod: Option<(f32, u8)>,
	pub debounce: Option<u8>,
	pub angle_snap: Option<bool>,
	pub motion_sync: Option<bool>,
	pub angle_tune: Option<i8>,
	pub ripple_control: Option<bool>,
	pub sleep_time: Option<u16>,
	pub hyper_mode: Option<bool>,
	pub turbo_mode: Option<bool>,
}

impl ProfileSnapshot {
	pub fn take(dev: &Device, profile: u8) -> Self {
		ProfileSnapshot {
			profile,
			polling_rate: dev.polling_rate(profile).ok(),
			dpi: dev.dpi_stages(profile).ok().filter(|(_, s)| !s.is_empty()),
			lod: dev.lod(profile).ok(),
			debounce: dev.debounce(profile).ok(),
			angle_snap: dev.angle_snap(profile).ok(),
			motion_sync: dev.motion_sync(profile).ok(),
			angle_tune: dev.angle_tune(profile).ok(),
			ripple_control: dev.ripple_control(profile).ok(),
			sleep_time: dev.sleep_time(profile).ok(),
			hyper_mode: dev.hyper_mode(profile).ok(),
			turbo_mode: dev.turbo_mode(profile).ok(),
		}
	}

	pub fn restore(&self, dev: &Device) -> Vec<String> {
		let p = self.profile;
		let mut errors = Vec::new();
		let mut run = |what: &str, r: Result<()>| {
			if let Err(e) = r {
				errors.push(format!("profile {p} {what}: {e}"));
			}
		};
		if let Some(r) = self.polling_rate {
			run("polling rate", dev.set_polling_rate(p, r));
		}
		if let Some((active, stages)) = &self.dpi {
			run("DPI stages", dev.set_dpi_stages(p, stages));
			run("active DPI", dev.set_active_dpi(p, *active));
		}
		if let Some((v, mode)) = self.lod {
			run("LOD", dev.set_lod(p, v, mode));
		}
		if let Some(v) = self.debounce {
			run("debounce", dev.set_debounce(p, v.min(15)));
		}
		if let Some(v) = self.angle_snap {
			run("angle snap", dev.set_angle_snap(p, v));
		}
		if let Some(v) = self.motion_sync {
			run("motion sync", dev.set_motion_sync(p, v));
		}
		if let Some(v) = self.angle_tune {
			run("angle tune", dev.set_angle_tune(p, v.clamp(-30, 30)));
		}
		if let Some(v) = self.ripple_control {
			run("ripple control", dev.set_ripple_control(p, v));
		}
		if let Some(v) = self.sleep_time {
			run("sleep time", dev.set_sleep_time(p, v));
		}
		if let Some(v) = self.hyper_mode {
			run("high-speed mode", dev.set_hyper_mode(p, v));
		}
		if let Some(v) = self.turbo_mode {
			run(
				"turbo mode",
				dev.set_turbo_mode(p, v && self.hyper_mode.unwrap_or(true)),
			);
		}
		errors
	}
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Snapshot {
	pub vid: u16,
	pub pid: u16,
	pub serial: Option<String>,
	pub active_profile: u8,
	pub profiles: Vec<ProfileSnapshot>,
}

impl Snapshot {
	pub fn take(dev: &Device) -> Option<Self> {
		let active_profile = dev.active_profile().ok()?;
		let count = dev.profile_count().unwrap_or(3);
		let profiles = (1..=count).map(|p| ProfileSnapshot::take(dev, p)).collect();
		Some(Snapshot {
			vid: dev.vid(),
			pid: dev.pid(),
			serial: dev.serial_number().ok().filter(|s| !s.is_empty()),
			active_profile,
			profiles,
		})
	}

	pub fn profile_count(&self) -> usize {
		self.profiles.len()
	}

	pub fn reopen(&self) -> Result<Device> {
		let matches: Vec<DeviceEntry> = list_devices()?
			.into_iter()
			.filter(|d| d.vid == self.vid && d.pid == self.pid)
			.collect();
		match matches.len() {
			0 => bail!("device {:#06x} not found", self.pid),
			1 => Device::open_entry(matches.into_iter().next().unwrap()),
			_ => {
				for m in matches {
					let dev = Device::open_entry(m)?;
					if self.serial.is_some() && dev.serial_number().ok() == self.serial {
						return Ok(dev);
					}
				}
				bail!(
					"several devices with PID {:#06x}; cannot tell which one to restore",
					self.pid
				)
			}
		}
	}

	pub fn restore_to(&self, dev: &Device) -> Vec<String> {
		let mut errors: Vec<String> = self.profiles.iter().flat_map(|p| p.restore(dev)).collect();
		if let Err(e) = dev.set_active_profile(self.active_profile) {
			errors.push(format!("active profile: {e}"));
		}
		errors
	}

	pub fn restore(&self) -> Result<()> {
		let dev = self.reopen()?;
		let errors = self.restore_to(&dev);
		if errors.is_empty() {
			Ok(())
		} else {
			bail!("{}", errors.join("; "))
		}
	}
}
