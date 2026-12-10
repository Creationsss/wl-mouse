use anyhow::{bail, Result};

use crate::models::Conn;

use super::*;

impl Device {
	pub fn polling_rates(&self) -> Vec<u16> {
		match (&self.model, self.conn) {
			(Some(m), Some(c)) => m.polling_rates(c),
			(None, Some(Conn::Dongle1k)) => vec![125, 250, 500, 1000],
			_ => vec![125, 250, 500, 1000, 2000, 4000, 8000],
		}
	}

	pub fn check_polling_rate(&self, rate: u16) -> Result<()> {
		let rates = self.polling_rates();
		if !rates.contains(&rate) {
			let list: Vec<String> = rates.iter().map(|r| r.to_string()).collect();
			bail!(
				"polling rate {rate} Hz is not supported here (valid: {})",
				list.join("/")
			);
		}
		Ok(())
	}

	pub fn dpi_limits(&self) -> (u16, u16, u16) {
		match &self.model {
			Some(m) => (50, m.dpi_max(), m.dpi_step()),
			None => (50, 26000, 50),
		}
	}

	pub fn check_dpi(&self, dpi: u16) -> Result<()> {
		let (min, max, step) = self.dpi_limits();
		if dpi < min || dpi > max {
			bail!("DPI {dpi} out of range ({min}-{max})");
		}
		if !dpi.is_multiple_of(step) {
			bail!("DPI {dpi} must be a multiple of {step}");
		}
		Ok(())
	}

	pub fn max_dpi_stages(&self) -> u8 {
		self.model.as_ref().map(|m| m.dpi_max_stages()).unwrap_or(6)
	}

	pub fn lod_options(&self) -> Vec<f32> {
		self.model
			.as_ref()
			.map(|m| m.lod_options())
			.unwrap_or_else(|| vec![1.0, 2.0])
	}

	pub fn lod_multi_gear(&self) -> bool {
		self.model.as_ref().is_some_and(|m| m.lod_multi_gear())
	}

	pub fn check_lod(&self, lod: f32, precise: bool) -> Result<u8> {
		if precise {
			if !self.lod_multi_gear() {
				bail!("precise LOD is only available on models with multi-gear LOD (HUAN M, BEAST X V2)");
			}
			let t = (lod * 10.0).round();
			if !(7.0..=17.0).contains(&t) || (lod * 10.0 - t).abs() > 0.01 {
				bail!("precise LOD must be 0.7-1.7 in 0.1 steps");
			}
			return Ok(LOD_MODE_PRECISE);
		}
		let opts = self.lod_options();
		if !opts.iter().any(|&x| (x - lod).abs() < 0.01) {
			let list: Vec<String> = opts.iter().map(|o| o.to_string()).collect();
			bail!("invalid LOD: {lod} (valid: {})", list.join(", "));
		}
		Ok(if self.lod_multi_gear() {
			LOD_MODE_STANDARD
		} else {
			LOD_MODE_PLAIN
		})
	}
}
