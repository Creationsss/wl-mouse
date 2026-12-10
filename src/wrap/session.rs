use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};

use super::fields::{apply_values, desired, fields_of, read_current, restore_fields, ALL_FIELDS};
use super::process::{owner_alive, Owner};
use super::request::{Request, Targets};
use super::state::{
	load_state, reopen, save_state, state_file, state_files, state_lock, DevKey, WrapState,
};
use crate::device::{Device, ProfileSnapshot};

pub(super) enum OpenFail {
	Unavailable(anyhow::Error),
	Invalid(anyhow::Error),
}

pub(super) struct Session {
	pub(super) dev: Option<Device>,
	pub(super) key: DevKey,
	pub(super) profile: u8,
	pub(super) targets: Targets,
	pub(super) limits: (u16, u16, u16),
	pub(super) before: Option<ProfileSnapshot>,
	pub(super) applied: bool,
	pub(super) registered: bool,
	pub(super) marked_dirty: bool,
}

impl Session {
	pub(super) fn open(
		path: Option<&str>,
		req: &Request,
	) -> std::result::Result<Session, OpenFail> {
		let dev = Device::open(path).map_err(OpenFail::Unavailable)?;
		if !dev.mouse_online {
			return Err(OpenFail::Unavailable(anyhow!(
				"the mouse is not connected to the dongle (switched off, asleep or out of range)"
			)));
		}
		let targets = req.targets(&dev).map_err(OpenFail::Invalid)?;
		if targets.is_empty() {
			return Err(OpenFail::Invalid(anyhow!(
				"nothing to change (no polling rates known for this device; pass --rate, --dpi, ...)"
			)));
		}
		let profile = dev.active_profile().map_err(OpenFail::Unavailable)?;
		let key = DevKey {
			path: dev.path().to_string(),
			vid: dev.vid(),
			pid: dev.pid(),
			serial: dev.serial_number().ok().filter(|s| !s.is_empty()),
		};
		let mut s = Session {
			limits: dev.dpi_limits(),
			dev: Some(dev),
			key,
			profile,
			targets,
			before: None,
			applied: false,
			registered: false,
			marked_dirty: false,
		};
		s.register().map_err(OpenFail::Unavailable)?;
		Ok(s)
	}

	pub(super) fn device(&mut self) -> Result<&Device> {
		if self.dev.is_none() {
			self.dev = Some(reopen(&self.key)?);
		}
		self.dev.as_ref().context("device unavailable")
	}

	pub(super) fn recover_others(&self, dev: &Device, dir: &Path, own: &Path) {
		for file in state_files(dir) {
			if file == own {
				continue;
			}
			let Ok(Some(st)) = load_state(&file) else {
				continue;
			};
			if !st.matches(&self.key) || st.owners.iter().any(owner_alive) {
				continue;
			}
			let Ok(Some(_g)) = crate::lock::try_named_lock(&format!("wrap-{}", st.path)) else {
				continue;
			};
			crate::elog!(
				"Warning: restoring settings left by an interrupted wrap ({})",
				file.display()
			);
			let errors = restore_interrupted(dev, &st);
			report_errors(&errors);
			if errors.is_empty() {
				let _ = std::fs::remove_file(&file);
			}
		}
	}

	pub(super) fn register(&mut self) -> Result<()> {
		let _g = state_lock(&self.key.path)?;
		let dir = crate::lock::runtime_dir();
		let file = state_file(&dir, &self.key.path);
		let dev = self.dev.as_ref().context("device unavailable")?;
		self.recover_others(dev, &dir, &file);
		let mut st = match load_state(&file) {
			Ok(s) => s,
			Err(e) => {
				crate::elog!("Warning: {e:#}; starting a new state file");
				None
			}
		};
		if let Some(s) = st.as_mut() {
			s.owners.retain(owner_alive);
			if s.owners.is_empty() {
				crate::elog!(
					"Warning: found settings left by an interrupted wrap (profile {}); restoring them first",
					s.profile
				);
				let errors = restore_interrupted(dev, s);
				if errors.is_empty() {
					let _ = std::fs::remove_file(&file);
					st = None;
				} else {
					report_errors(&errors);
					if s.profile != self.profile {
						bail!(
							"could not restore the settings saved in {}; run `wl-mouse restore`",
							file.display()
						);
					}
					crate::elog!("Warning: keeping the previously saved original values");
				}
			}
		}
		let mut st = st.unwrap_or_else(|| WrapState::new(&self.key, self.profile));
		self.profile = st.profile;
		let cur = read_current(dev, self.profile, &self.targets)?;
		st.merge_original(&cur);
		st.add_owner(Owner::me());
		save_state(&file, &st)?;
		self.registered = true;
		Ok(())
	}

	pub(super) fn mark_dirty(&mut self) -> Result<()> {
		if self.marked_dirty {
			return Ok(());
		}
		let _g = state_lock(&self.key.path)?;
		let file = state_file(&crate::lock::runtime_dir(), &self.key.path);
		let Some(mut st) = load_state(&file)? else {
			bail!("state file {} disappeared", file.display());
		};
		if !st.dirty {
			st.dirty = true;
			save_state(&file, &st)?;
		}
		self.marked_dirty = true;
		Ok(())
	}

	pub(super) fn apply(&mut self, label: &str) -> Result<()> {
		self.mark_dirty()?;
		let (p, t, limits) = (self.profile, self.targets.clone(), self.limits);
		let result = (|| {
			let dev = self.device()?;
			let cur = read_current(dev, p, &t)?;
			let want = desired(&cur, &t, limits);
			match apply_values(dev, p, &cur, &want) {
				Ok(changes) => Ok((cur, changes)),
				Err(f) => {
					if !f.rollback.is_empty() {
						crate::elog!("Warning: rollback was incomplete:");
						report_errors(&f.rollback);
					}
					Err(f.error.context(format!("setting {}", f.field.label())))
				}
			}
		})();
		match result {
			Ok((cur, changes)) => {
				if changes.is_empty() {
					crate::elog!("{label}: settings already as requested (profile {p})");
				}
				for c in changes {
					crate::elog!("{label}: {c}");
				}
				self.before = Some(cur);
				self.applied = true;
				Ok(())
			}
			Err(e) => {
				self.dev = None;
				Err(e)
			}
		}
	}

	pub(super) fn revert(&mut self, label: &str) -> Result<()> {
		if !self.applied {
			return Ok(());
		}
		let Some(before) = self.before.clone() else {
			self.applied = false;
			return Ok(());
		};
		let p = self.profile;
		let errors = match self.device() {
			Ok(dev) => restore_fields(dev, p, &before, &fields_of(&before)),
			Err(e) => vec![format!("{e:#}")],
		};
		if errors.is_empty() {
			self.applied = false;
			crate::elog!("{label}: settings restored");
			Ok(())
		} else {
			self.dev = None;
			bail!("{}", errors.join("; "))
		}
	}

	pub(super) fn restore_original(&mut self, st: &WrapState) -> Vec<String> {
		match self.device() {
			Ok(dev) => restore_fields(dev, st.profile, &st.original, &ALL_FIELDS),
			Err(e) => vec![format!("{e:#}")],
		}
	}

	pub(super) fn finish(&mut self) {
		if !self.registered {
			return;
		}
		self.registered = false;
		let _g = match state_lock(&self.key.path) {
			Ok(g) => Some(g),
			Err(e) => {
				crate::elog!("Warning: {e:#}");
				None
			}
		};
		let file = state_file(&crate::lock::runtime_dir(), &self.key.path);
		let st = match load_state(&file) {
			Ok(s) => s,
			Err(e) => {
				crate::elog!("Warning: {e:#}");
				None
			}
		};
		let Some(mut st) = st else {
			if let Err(e) = self.revert("Restored") {
				crate::elog!("Warning: could not restore settings: {e:#}");
			}
			return;
		};
		if !st.release(std::process::id(), owner_alive) {
			if let Err(e) = self.revert("Restored") {
				crate::elog!("Warning: could not undo this wrap's settings: {e:#}");
			}
			if let Err(e) = save_state(&file, &st) {
				crate::elog!("Warning: {e:#}");
			}
			crate::elog!(
				"Another wrap is still running for this device; it will restore the original settings"
			);
			return;
		}
		if !st.dirty {
			let _ = std::fs::remove_file(&file);
			return;
		}
		let mut errors = self.restore_original(&st);
		if !errors.is_empty() {
			self.dev = None;
			std::thread::sleep(std::time::Duration::from_millis(500));
			errors = self.restore_original(&st);
		}
		if errors.is_empty() {
			let _ = std::fs::remove_file(&file);
			self.applied = false;
			crate::elog!("Restored: original settings (profile {})", st.profile);
		} else {
			crate::elog!("Warning: some settings could not be restored:");
			report_errors(&errors);
			if let Err(e) = save_state(&file, &st) {
				crate::elog!("Warning: {e:#}");
			}
			crate::elog!(
				"The original values are kept in {}; run `wl-mouse restore` once the mouse is reachable",
				file.display()
			);
		}
	}
}

impl Drop for Session {
	fn drop(&mut self) {
		self.finish();
	}
}

fn restore_interrupted(dev: &Device, st: &WrapState) -> Vec<String> {
	if st.dirty {
		restore_fields(dev, st.profile, &st.original, &ALL_FIELDS)
	} else {
		Vec::new()
	}
}

fn report_errors(errors: &[String]) {
	for e in errors {
		crate::elog!("Warning:   {e}");
	}
}

pub(super) fn finish_and_exit(session: Option<Session>, code: i32) -> ! {
	if let Some(mut s) = session {
		s.finish();
	}
	std::process::exit(code)
}
