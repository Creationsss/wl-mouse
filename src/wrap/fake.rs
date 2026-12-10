use std::cell::RefCell;

use anyhow::{bail, Result};

use super::mouse::Mouse;

#[derive(Default)]
pub(super) struct Fake {
	pub(super) rate: RefCell<u16>,
	pub(super) dpi: RefCell<(u8, Vec<(u16, u16)>)>,
	pub(super) lod: RefCell<(f32, u8)>,
	pub(super) debounce: RefCell<u8>,
	pub(super) hyper: RefCell<bool>,
	pub(super) turbo: RefCell<bool>,
	pub(super) writes: RefCell<Vec<String>>,
	pub(super) fail_on: RefCell<Option<&'static str>>,
}

impl Fake {
	pub(super) fn new() -> Self {
		let f = Fake::default();
		*f.rate.borrow_mut() = 1000;
		*f.dpi.borrow_mut() = (2, vec![(400, 400), (800, 1600), (1600, 1600)]);
		*f.lod.borrow_mut() = (1.0, 0);
		*f.debounce.borrow_mut() = 4;
		f
	}
	fn w(&self, what: &'static str) -> Result<()> {
		if *self.fail_on.borrow() == Some(what) {
			bail!("{what} timed out");
		}
		self.writes.borrow_mut().push(what.into());
		Ok(())
	}
}

impl Mouse for Fake {
	fn polling_rate(&self, _: u8) -> Result<u16> {
		Ok(*self.rate.borrow())
	}
	fn set_polling_rate(&self, _: u8, r: u16) -> Result<()> {
		self.w("rate")?;
		*self.rate.borrow_mut() = r;
		Ok(())
	}
	fn dpi_stages(&self, _: u8) -> Result<(u8, Vec<(u16, u16)>)> {
		Ok(self.dpi.borrow().clone())
	}
	fn set_dpi_stages(&self, _: u8, s: &[(u16, u16)]) -> Result<()> {
		self.w("stages")?;
		self.dpi.borrow_mut().1 = s.to_vec();
		Ok(())
	}
	fn set_active_dpi(&self, _: u8, a: u8) -> Result<()> {
		self.w("active")?;
		self.dpi.borrow_mut().0 = a;
		Ok(())
	}
	fn lod(&self, _: u8) -> Result<(f32, u8)> {
		Ok(*self.lod.borrow())
	}
	fn set_lod(&self, _: u8, l: f32, m: u8) -> Result<()> {
		self.w("lod")?;
		*self.lod.borrow_mut() = (l, m);
		Ok(())
	}
	fn debounce(&self, _: u8) -> Result<u8> {
		Ok(*self.debounce.borrow())
	}
	fn set_debounce(&self, _: u8, d: u8) -> Result<()> {
		self.w("debounce")?;
		*self.debounce.borrow_mut() = d;
		Ok(())
	}
	fn hyper_mode(&self, _: u8) -> Result<bool> {
		Ok(*self.hyper.borrow())
	}
	fn set_hyper_mode(&self, _: u8, on: bool) -> Result<()> {
		self.w("hyper")?;
		*self.hyper.borrow_mut() = on;
		Ok(())
	}
	fn turbo_mode(&self, _: u8) -> Result<bool> {
		Ok(*self.turbo.borrow())
	}
	fn set_turbo_mode(&self, _: u8, on: bool) -> Result<()> {
		self.w("turbo")?;
		*self.turbo.borrow_mut() = on;
		Ok(())
	}
}
