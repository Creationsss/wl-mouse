use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::LCD512_DEVICE_ID;
use crate::consts::*;
use crate::models::{hex_u16, Model};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
	Mouse,
	Dongle,
	Dongle1k,
}

impl Kind {
	pub(super) const ALL: [Kind; 3] = [Kind::Mouse, Kind::Dongle, Kind::Dongle1k];

	pub(super) fn pids(self, model: &Model) -> (Option<u16>, Option<u16>) {
		match self {
			Kind::Mouse => (model.wired_pid(), hex_u16(&model.device_bl_pid)),
			Kind::Dongle => (hex_u16(&model.dongle_8k), hex_u16(&model.recv_bl_pid)),
			Kind::Dongle1k => (hex_u16(&model.dongle_1k), hex_u16(&model.recv_1k_bl_pid)),
		}
	}

	pub(crate) fn label(self) -> &'static str {
		match self {
			Kind::Mouse => "mouse",
			Kind::Dongle => "8K dongle",
			Kind::Dongle1k => "1K dongle",
		}
	}
}

#[derive(Clone, Debug)]
pub struct Target {
	pub kind: Kind,
	pub model: Model,
	pub app_pid: u16,
	pub bl_vid: u16,
	pub bl_pid: u16,
	pub files: [Option<String>; 2],
	pub multi_hex: bool,
	pub lcd512: bool,
}

impl Target {
	pub fn same_pid_bl(&self) -> bool {
		self.bl_vid == WL_VID && self.bl_pid == self.app_pid
	}

	pub fn exit_normal(&self) -> bool {
		self.kind == Kind::Mouse
			&& (self.same_pid_bl()
				|| self.model.is_folder("WLX_HUANM")
				|| self.model.is_folder("WL_X_V2"))
	}

	pub(super) fn is_x_v2(&self) -> bool {
		self.model.is_folder("WL_X_V2") || self.model.uses_lcd512()
	}

	pub(super) fn version_device_id(&self) -> u8 {
		if self.kind == Kind::Mouse {
			2
		} else {
			0
		}
	}

	pub(super) fn uses_512(&self, mcu: usize) -> bool {
		self.lcd512 && mcu == 1
	}

	pub(super) fn mcu_device_id(&self, mcu: usize) -> u8 {
		match mcu {
			0 => 0,
			_ if self.uses_512(mcu) => LCD512_DEVICE_ID,
			_ => 1,
		}
	}

	pub(super) fn snapshot_path(&self) -> PathBuf {
		crate::lock::runtime_dir().join(format!("update-snapshot-{:04x}.json", self.app_pid))
	}
}

fn nonempty(s: &str) -> Option<String> {
	let s = s.trim();
	(!s.is_empty()).then(|| s.to_string())
}

fn bl_ids(vid: &str, pid: &str, what: &str, model: &Model) -> Result<(u16, u16)> {
	let vid = hex_u16(vid)
		.with_context(|| format!("{}: missing {what} bootloader VID", model.model_en))?;
	let pid = hex_u16(pid)
		.with_context(|| format!("{}: missing {what} bootloader PID", model.model_en))?;
	if vid != WL_VID {
		bail!(
			"{}: {what} bootloader VID {vid:04x} is not {WL_VID:04x}; refusing to flash",
			model.model_en
		);
	}
	Ok((vid, pid))
}

fn target_for(model: &Model, kind: Kind) -> Result<Target> {
	let (app, (bl_vid, bl_pid), files) = match kind {
		Kind::Mouse => (
			model.wired_pid(),
			bl_ids(&model.device_bl_vid, &model.device_bl_pid, "mouse", model)?,
			[nonempty(&model.device_fw_00), nonempty(&model.device_fw_01)],
		),
		Kind::Dongle => (
			hex_u16(&model.dongle_8k),
			bl_ids(&model.recv_bl_vid, &model.recv_bl_pid, "dongle", model)?,
			[nonempty(&model.recv_fw_00), nonempty(&model.recv_fw_01)],
		),
		Kind::Dongle1k => (
			hex_u16(&model.dongle_1k),
			bl_ids(
				&model.recv_1k_bl_vid,
				&model.recv_1k_bl_pid,
				"1K dongle",
				model,
			)?,
			[nonempty(&model.recv_1k_fw_00), None],
		),
	};
	let app_pid = app.with_context(|| format!("{}: no {} PID", model.model_en, kind.label()))?;
	if files[0].is_none() {
		bail!(
			"no firmware file listed for the {} {}",
			model.model_en,
			kind.label()
		);
	}
	Ok(Target {
		kind,
		model: model.clone(),
		app_pid,
		bl_vid,
		bl_pid,
		files,
		multi_hex: kind == Kind::Dongle && model.one_mcu_multi_hex.trim() == "1",
		lcd512: kind == Kind::Dongle && model.uses_lcd512(),
	})
}

fn matches_pid(model: &Model, kind: Kind, pid: u16) -> (bool, bool) {
	let (app, bl) = kind.pids(model);
	let is_app = app == Some(pid);
	let is_bl = bl == Some(pid) && !is_app;
	(is_app, is_bl)
}

pub fn find_target(
	models: &[Model],
	vid: u16,
	pid: u16,
	prefer: Option<&str>,
) -> Result<(Target, bool)> {
	if vid != WL_VID {
		bail!("firmware updates are only supported for VID {WL_VID:04x} devices (got {vid:04x})");
	}
	let mut found: Vec<(&Model, Kind, bool)> = Vec::new();
	for m in models {
		for kind in Kind::ALL {
			let (is_app, is_bl) = matches_pid(m, kind, pid);
			if is_app || is_bl {
				found.push((m, kind, is_bl));
			}
		}
	}
	if found.is_empty() {
		bail!("no firmware configuration for {vid:04x}:{pid:04x}");
	}
	if let Some(name) = prefer {
		if let Some(i) = found.iter().position(|(m, _, _)| m.model_en == name) {
			found.swap(0, i);
		}
	}
	let (m, kind, in_bl) = found[0];
	let target = target_for(m, kind)?;
	for (other, okind, _) in &found[1..] {
		if *okind != kind {
			continue;
		}
		if let Ok(t) = target_for(other, *okind) {
			if t.files != target.files && prefer.is_none() {
				bail!(
					"{vid:04x}:{pid:04x} is shared by {} and {} with different firmware; \
					 connect the device directly (wired) or select it with --device",
					m.model_en,
					other.model_en
				);
			}
		}
	}
	Ok((target, in_bl))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::models;

	fn model(name: &str) -> Model {
		models::bundled()
			.iter()
			.find(|m| m.model_en == name)
			.unwrap()
			.clone()
	}

	#[test]
	fn targets_classic_mouse_and_dongle() {
		let models = models::bundled();
		let (t, in_bl) = find_target(models, WL_VID, 0xA869, None).unwrap();
		assert_eq!(t.kind, Kind::Mouse);
		assert!(!in_bl);
		assert_eq!((t.bl_vid, t.bl_pid), (WL_VID, 0xB869));
		assert!(t.files[0].is_some() && t.files[1].is_none());
		assert!(!t.exit_normal() && !t.same_pid_bl());

		let (t, in_bl) = find_target(models, WL_VID, 0xB868, None).unwrap();
		assert_eq!(t.kind, Kind::Dongle);
		assert!(in_bl);
		assert_eq!(t.app_pid, 0xA868);
		assert!(t.files[0].as_deref().unwrap().contains("305"));
		assert!(t.files[1].as_deref().unwrap().contains("820"));
	}

	#[test]
	fn targets_same_pid_and_lcd512() {
		let models = models::bundled();
		let (m, _) = find_target(models, WL_VID, 0xA859, None).unwrap();
		assert_eq!(m.model.model_en, "HUAN M");
		assert!(m.same_pid_bl() && m.exit_normal());
		let (x, in_bl) = find_target(models, WL_VID, 0xA857, None).unwrap();
		assert!(!in_bl);
		assert!(x.same_pid_bl() && x.exit_normal() && !x.lcd512);
		let (d, _) = find_target(models, WL_VID, 0xA856, None).unwrap();
		assert_eq!(d.kind, Kind::Dongle);
		assert!(d.lcd512 && d.multi_hex && d.same_pid_bl() && !d.exit_normal());
		assert!(d.uses_512(1) && !d.uses_512(0));
		assert_eq!(d.mcu_device_id(1), LCD512_DEVICE_ID);
		assert_eq!(d.mcu_device_id(0), 0);
	}

	#[test]
	fn targets_1k_and_huan_dongle() {
		let models = models::bundled();
		let (t, in_bl) = find_target(models, WL_VID, 0xA882, None).unwrap();
		assert_eq!(t.kind, Kind::Dongle1k);
		assert!(!in_bl);
		assert_eq!(t.bl_pid, 0xB882);
		assert!(t.files[0].as_deref().unwrap().starts_with("WL_1K_Dongle"));
		assert!(t.files[1].is_none());
		let (t, in_bl) = find_target(models, WL_VID, 0xB882, None).unwrap();
		assert!(in_bl && t.kind == Kind::Dongle1k);

		let (h, _) = find_target(models, WL_VID, 0xA863, None).unwrap();
		assert_eq!(h.kind, Kind::Dongle);
		assert!(h.multi_hex && !h.lcd512);
		assert_eq!(h.mcu_device_id(1), 1);

		let (g, _) = find_target(models, WL_VID, 0xA861, None).unwrap();
		assert!(g.files[0].is_some() && g.files[1].is_some());
		assert!(!g.multi_hex);
	}

	#[test]
	fn mcu_index_does_not_shift() {
		let mut m = model("BEAST G");
		m.device_fw_00 = String::new();
		assert!(target_for(&m, Kind::Mouse).is_err());
		let mut m = model("BEAST G");
		m.device_fw_01 = " ".into();
		let t = target_for(&m, Kind::Mouse).unwrap();
		assert!(t.files[0].is_some() && t.files[1].is_none());
	}

	#[test]
	fn rejects_foreign_bootloader_vid() {
		let mut m = model("BEAST MINI PRO");
		m.device_bl_vid = "1234".into();
		assert!(target_for(&m, Kind::Mouse).is_err());
		assert!(find_target(models::bundled(), 0x373E, 0x0065, None).is_err());
	}

	#[test]
	fn snapshot_path_is_per_pid() {
		let (t, _) = find_target(models::bundled(), WL_VID, 0xA869, None).unwrap();
		assert!(t
			.snapshot_path()
			.to_string_lossy()
			.ends_with("update-snapshot-a869.json"));
	}
}
