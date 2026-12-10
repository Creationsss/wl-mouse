use anyhow::{bail, Context, Result};

use super::*;

impl Device {
	pub fn firmware_version(&self) -> Result<String> {
		self.firmware_version_of(0x02)
	}

	pub fn firmware_version_of(&self, device_id: u8) -> Result<String> {
		let resp = self.query(&build_get_firmware(device_id))?;
		Ok(parse_firmware(&resp, self.hid_index))
	}

	pub fn dongle_firmware_version(&self) -> Result<String> {
		self.firmware_version_of(0x00)
	}

	pub fn battery(&self) -> Result<Option<(u8, bool)>> {
		let resp = self.query(&build_get_battery())?;
		Ok(parse_battery(&resp, self.hid_index))
	}

	pub fn serial_number(&self) -> Result<String> {
		let resp = self.query(&build_get_sn())?;
		Ok(parse_sn(&resp, self.hid_index))
	}

	pub fn active_profile(&self) -> Result<u8> {
		let resp = self.query(&build_get_profile_id())?;
		Ok(at(&resp, self.hid_index, 7))
	}

	pub fn profile_count(&self) -> Result<u8> {
		let resp = self.query(&build_get_profile_count())?;
		let n = at(&resp, self.hid_index, 7);
		Ok(if (1..=8).contains(&n) { n } else { 3 })
	}

	pub fn check_profile(&self, id: u8) -> Result<()> {
		let n = self.profile_count()?;
		if !(1..=n).contains(&id) {
			bail!("profile must be 1-{n}");
		}
		Ok(())
	}

	pub fn resolve_profile(&self, profile: Option<u8>) -> Result<u8> {
		match profile {
			Some(p) => {
				self.check_profile(p)?;
				Ok(p)
			}
			None => self.active_profile(),
		}
	}

	pub fn set_active_profile(&self, id: u8) -> Result<()> {
		self.query(&build_set_profile_id(id))?;
		Ok(())
	}

	pub fn polling_rate(&self, profile: u8) -> Result<u16> {
		let resp = self.query(&build_get_polling_rate(profile))?;
		parse_polling_rate(&resp, self.hid_index).with_context(|| {
			format!(
				"device reported an unknown polling rate code {:#04x}",
				resp_u8(&resp, self.hid_index)
			)
		})
	}

	pub fn set_polling_rate(&self, profile: u8, rate: u16) -> Result<()> {
		let buf = build_set_polling_rate(profile, rate)
			.with_context(|| format!("invalid polling rate {rate}"))?;
		self.query(&buf)?;
		Ok(())
	}

	pub fn dpi_stages(&self, profile: u8) -> Result<(u8, Vec<(u16, u16)>)> {
		let active_resp = self.query(&build_get_active_dpi(profile))?;
		let active = resp_u8(&active_resp, self.hid_index);
		let stages_resp = self.query(&build_get_dpi_stages(profile, self.max_dpi_stages()))?;
		let stages = parse_dpi_stages(&stages_resp, self.hid_index);
		let active = if stages.is_empty() {
			1
		} else {
			active.clamp(1, stages.len() as u8)
		};
		Ok((active, stages))
	}

	pub fn dpi_special(&self, profile: u8) -> Result<Option<(u16, u16)>> {
		let resp = self.query(&build_get_dpi_special(profile))?;
		Ok(parse_dpi_special(&resp, self.hid_index))
	}

	pub fn has_dpi_special(&self) -> bool {
		self.model.as_ref().is_some_and(|m| m.has_dpi_special())
	}

	pub fn set_dpi_stages(&self, profile: u8, stages: &[(u16, u16)]) -> Result<()> {
		if stages.is_empty() || stages.len() > self.max_dpi_stages() as usize {
			bail!("DPI stage count must be 1-{}", self.max_dpi_stages());
		}
		self.query(&build_set_dpi_stages(profile, stages))?;
		Ok(())
	}

	pub fn set_active_dpi(&self, profile: u8, stage: u8) -> Result<()> {
		self.query(&build_set_active_dpi(profile, stage))?;
		Ok(())
	}

	pub fn lod(&self, profile: u8) -> Result<(f32, u8)> {
		let resp = self.query(&build_get_lod(profile))?;
		Ok(parse_lod(&resp, self.hid_index))
	}

	pub fn set_lod(&self, profile: u8, lod: f32, mode: u8) -> Result<()> {
		self.query(&build_set_lod(profile, lod, mode))?;
		Ok(())
	}

	pub fn debounce(&self, profile: u8) -> Result<u8> {
		let resp = self.query(&build_get_debounce(profile))?;
		Ok(resp_u8(&resp, self.hid_index))
	}

	pub fn set_debounce(&self, profile: u8, ms: u8) -> Result<()> {
		if ms > 15 {
			bail!("debounce must be 0-15 ms");
		}
		self.query(&build_set_debounce(profile, ms))?;
		Ok(())
	}

	pub fn angle_snap(&self, profile: u8) -> Result<bool> {
		let resp = self.query(&build_get_angle_snap(profile))?;
		Ok(resp_bool(&resp, self.hid_index))
	}

	pub fn set_angle_snap(&self, profile: u8, enabled: bool) -> Result<()> {
		self.query(&build_set_angle_snap(profile, enabled))?;
		Ok(())
	}

	pub fn motion_sync(&self, profile: u8) -> Result<bool> {
		let resp = self.query(&build_get_motion_sync(profile))?;
		Ok(resp_bool(&resp, self.hid_index))
	}

	pub fn set_motion_sync(&self, profile: u8, enabled: bool) -> Result<()> {
		self.query(&build_set_motion_sync(profile, enabled))?;
		Ok(())
	}

	pub fn angle_tune(&self, profile: u8) -> Result<i8> {
		let resp = self.query(&build_get_angle_tune(profile))?;
		Ok(decode_angle_tune(resp_u8(&resp, self.hid_index)))
	}

	pub fn set_angle_tune(&self, profile: u8, value: i8) -> Result<()> {
		if !(-30..=30).contains(&value) {
			bail!("angle tune must be -30 to 30");
		}
		self.query(&build_set_angle_tune(profile, value))?;
		Ok(())
	}

	pub fn hyper_mode(&self, profile: u8) -> Result<bool> {
		let resp = self.query(&build_get_hyper_mode(profile))?;
		Ok(resp_bool(&resp, self.hid_index))
	}

	pub fn set_hyper_mode(&self, profile: u8, enabled: bool) -> Result<()> {
		self.query(&build_set_hyper_mode(profile, enabled))?;
		Ok(())
	}

	pub fn turbo_mode(&self, profile: u8) -> Result<bool> {
		let resp = self.query(&build_get_turbo_mode(profile))?;
		Ok(resp_bool(&resp, self.hid_index))
	}

	pub fn set_turbo_mode(&self, profile: u8, enabled: bool) -> Result<()> {
		self.query(&build_set_turbo_mode(profile, enabled))?;
		Ok(())
	}

	pub fn ripple_control(&self, profile: u8) -> Result<bool> {
		let resp = self.query(&build_get_ripple_control(profile))?;
		Ok(resp_bool(&resp, self.hid_index))
	}

	pub fn set_ripple_control(&self, profile: u8, enabled: bool) -> Result<()> {
		self.query(&build_set_ripple_control(profile, enabled))?;
		Ok(())
	}

	pub fn sleep_time(&self, profile: u8) -> Result<u16> {
		let resp = self.query(&build_get_sleep_time(profile))?;
		Ok(parse_sleep_time(&resp, self.hid_index))
	}

	pub fn set_sleep_time(&self, profile: u8, seconds: u16) -> Result<()> {
		self.query(&build_set_sleep_time(profile, seconds))?;
		Ok(())
	}
}
