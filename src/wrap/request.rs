use anyhow::{bail, Result};

use super::WrapArgs;
use crate::device::Device;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Targets {
	pub(super) rate: Option<u16>,
	pub(super) dpi: Option<u16>,
	pub(super) lod: Option<(f32, u8)>,
	pub(super) debounce: Option<u8>,
	pub(super) high_speed: bool,
	pub(super) turbo: bool,
}

impl Targets {
	pub(super) fn is_empty(&self) -> bool {
		self.rate.is_none()
			&& self.dpi.is_none()
			&& self.lod.is_none()
			&& self.debounce.is_none()
			&& !self.high_speed
			&& !self.turbo
	}
}

#[derive(Clone, Debug)]
pub(super) struct Request {
	pub(super) rate: Option<u16>,
	pub(super) dpi: Option<u16>,
	pub(super) lod: Option<f32>,
	pub(super) debounce: Option<u8>,
	pub(super) high_speed: bool,
	pub(super) turbo: bool,
}

impl Request {
	pub(super) fn new(a: &WrapArgs) -> Result<Self> {
		if a.debounce.is_some_and(|d| d > 15) {
			bail!("debounce must be 0-15 ms");
		}
		Ok(Request {
			rate: a.rate,
			dpi: a.dpi,
			lod: a.lod,
			debounce: a.debounce,
			high_speed: a.high_speed || a.turbo,
			turbo: a.turbo,
		})
	}

	pub(super) fn wants_default_rate(&self) -> bool {
		self.rate.is_none()
			&& self.dpi.is_none()
			&& self.lod.is_none()
			&& self.debounce.is_none()
			&& !self.high_speed
	}

	pub(super) fn targets(&self, dev: &Device) -> Result<Targets> {
		let rate = match self.rate {
			Some(r) => Some(r),
			None if self.wants_default_rate() => dev.polling_rates().into_iter().max(),
			None => None,
		};
		if let Some(r) = rate {
			dev.check_polling_rate(r)?;
		}
		if let Some(d) = self.dpi {
			dev.check_dpi(d)?;
		}
		let lod = match self.lod {
			Some(v) => Some((v, dev.check_lod(v, false)?)),
			None => None,
		};
		Ok(Targets {
			rate,
			dpi: self.dpi,
			lod,
			debounce: self.debounce,
			high_speed: self.high_speed,
			turbo: self.turbo,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn request_validation() {
		let args = |debounce| WrapArgs {
			rate: None,
			dpi: None,
			lod: None,
			debounce,
			high_speed: false,
			turbo: true,
			focus: false,
			command: vec!["true".into()],
		};
		assert!(Request::new(&args(Some(16))).is_err());
		let r = Request::new(&args(Some(15))).unwrap();
		assert!(r.high_speed);
		assert!(!r.wants_default_rate());
		let r = Request::new(&WrapArgs {
			turbo: false,
			..args(None)
		})
		.unwrap();
		assert!(r.wants_default_rate());
	}
}
