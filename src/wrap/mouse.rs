use anyhow::Result;

use crate::device::Device;

pub trait Mouse {
	fn polling_rate(&self, p: u8) -> Result<u16>;
	fn set_polling_rate(&self, p: u8, rate: u16) -> Result<()>;
	fn dpi_stages(&self, p: u8) -> Result<(u8, Vec<(u16, u16)>)>;
	fn set_dpi_stages(&self, p: u8, stages: &[(u16, u16)]) -> Result<()>;
	fn set_active_dpi(&self, p: u8, stage: u8) -> Result<()>;
	fn lod(&self, p: u8) -> Result<(f32, u8)>;
	fn set_lod(&self, p: u8, lod: f32, mode: u8) -> Result<()>;
	fn debounce(&self, p: u8) -> Result<u8>;
	fn set_debounce(&self, p: u8, ms: u8) -> Result<()>;
	fn hyper_mode(&self, p: u8) -> Result<bool>;
	fn set_hyper_mode(&self, p: u8, on: bool) -> Result<()>;
	fn turbo_mode(&self, p: u8) -> Result<bool>;
	fn set_turbo_mode(&self, p: u8, on: bool) -> Result<()>;
}

impl Mouse for Device {
	fn polling_rate(&self, p: u8) -> Result<u16> {
		Device::polling_rate(self, p)
	}
	fn set_polling_rate(&self, p: u8, rate: u16) -> Result<()> {
		Device::set_polling_rate(self, p, rate)
	}
	fn dpi_stages(&self, p: u8) -> Result<(u8, Vec<(u16, u16)>)> {
		Device::dpi_stages(self, p)
	}
	fn set_dpi_stages(&self, p: u8, stages: &[(u16, u16)]) -> Result<()> {
		Device::set_dpi_stages(self, p, stages)
	}
	fn set_active_dpi(&self, p: u8, stage: u8) -> Result<()> {
		Device::set_active_dpi(self, p, stage)
	}
	fn lod(&self, p: u8) -> Result<(f32, u8)> {
		Device::lod(self, p)
	}
	fn set_lod(&self, p: u8, lod: f32, mode: u8) -> Result<()> {
		Device::set_lod(self, p, lod, mode)
	}
	fn debounce(&self, p: u8) -> Result<u8> {
		Device::debounce(self, p)
	}
	fn set_debounce(&self, p: u8, ms: u8) -> Result<()> {
		Device::set_debounce(self, p, ms)
	}
	fn hyper_mode(&self, p: u8) -> Result<bool> {
		Device::hyper_mode(self, p)
	}
	fn set_hyper_mode(&self, p: u8, on: bool) -> Result<()> {
		Device::set_hyper_mode(self, p, on)
	}
	fn turbo_mode(&self, p: u8) -> Result<bool> {
		Device::turbo_mode(self, p)
	}
	fn set_turbo_mode(&self, p: u8, on: bool) -> Result<()> {
		Device::set_turbo_mode(self, p, on)
	}
}
