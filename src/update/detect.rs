use anyhow::{bail, Result};
use serde::Serialize;

use super::{find_target, Kind, Target, LCD512_DEVICE_ID};
use crate::bootloader::{self as blm, fmt_app_version, Bl, Bl512};
use crate::consts::*;
use crate::device::Device;
use crate::models::Model;

#[derive(Serialize, Default, Clone, Debug)]
pub struct Versions {
	pub mcu0: Option<String>,
	pub mcu1: Option<String>,
}

fn app_version_via(dev: &Device, id: u8) -> Option<String> {
	dev.query(&blm::pkt_app_version(id))
		.ok()
		.and_then(|r| blm::parse_app_version(&r))
		.map(fmt_app_version)
}

pub(super) fn read_versions(dev: &Device, t: &Target) -> Versions {
	let id = t.version_device_id();
	let mcu0 = app_version_via(dev, id).or_else(|| {
		if id != 0 {
			app_version_via(dev, 0)
		} else {
			None
		}
	});
	let mcu1 = match &t.files[1] {
		None => None,
		Some(_) if t.lcd512 && !dev.is_demo() => Bl512::open(WL_VID, t.app_pid)
			.ok()
			.and_then(|b| b.app_version(LCD512_DEVICE_ID))
			.map(fmt_app_version),
		Some(_) => app_version_via(dev, 1),
	};
	Versions { mcu0, mcu1 }
}

pub(super) enum Start {
	App(Box<Device>),
	Bootloader,
}

fn bl_pids(models: &[Model]) -> Vec<u16> {
	let mut out = Vec::new();
	for m in models {
		for kind in Kind::ALL {
			let (app, bl) = kind.pids(m);
			if let Some(bl) = bl {
				if Some(bl) != app && !out.contains(&bl) {
					out.push(bl);
				}
			}
		}
	}
	out
}

fn find_bootloader(models: &[Model], path: Option<&str>) -> Result<Option<u16>> {
	let api = crate::demo::hid_api()?;
	let mut hits: Vec<(u16, Vec<blm::HidNode>)> = Vec::new();
	for pid in bl_pids(models) {
		let nodes = blm::list_nodes(&api, WL_VID, pid);
		if nodes.is_empty() {
			continue;
		}
		if let Some(p) = path {
			if !nodes.iter().any(|n| n.path == p) {
				continue;
			}
		}
		hits.push((pid, nodes));
	}
	let devices: usize = hits
		.iter()
		.map(|(_, n)| blm::physical_devices(n).len())
		.sum();
	match devices {
		0 => Ok(None),
		1 => Ok(Some(hits[0].0)),
		_ => bail!("several devices are in bootloader mode; unplug all but one"),
	}
}

fn may_be_in_bootloader(e: &anyhow::Error) -> bool {
	let m = e.to_string();
	m.contains("no WLmouse device found")
		|| m.contains("no HID device at")
		|| m.contains("not the WLmouse command interface")
}

pub(super) fn app_target(models: &[Model], dev: &Device) -> Result<(Target, bool)> {
	let prefer = dev.model().map(|m| m.model_en.clone());
	find_target(models, dev.vid(), dev.pid(), prefer.as_deref())
}

#[cfg(feature = "gui")]
pub(crate) struct Installed {
	pub(crate) model: String,
	pub(crate) kind: Kind,
	pub(crate) two_mcus: bool,
	pub(crate) versions: Versions,
}

#[cfg(feature = "gui")]
pub(crate) fn installed_versions(dev: &Device) -> Result<Installed> {
	let (t, in_bl) = app_target(crate::models::bundled(), dev)?;
	if in_bl {
		bail!("the device is in bootloader mode");
	}
	let versions = read_versions(dev, &t);
	Ok(Installed {
		model: t.model.model_en.clone(),
		kind: t.kind,
		two_mcus: t.files[1].is_some(),
		versions,
	})
}

pub(super) fn locate(models: &[Model], path: Option<&str>) -> Result<(Target, Start, Versions)> {
	match Device::open(path) {
		Ok(dev) => {
			let (t, in_bl) = app_target(models, &dev)?;
			if in_bl {
				drop(dev);
				return Ok((t, Start::Bootloader, Versions::default()));
			}
			let v = read_versions(&dev, &t);
			if v.mcu0.is_none() && t.same_pid_bl() {
				drop(dev);
				if let Ok(mut bl) = Bl::open(t.bl_vid, t.bl_pid) {
					if bl.strict_bl(0).is_some() {
						return Ok((t, Start::Bootloader, v));
					}
				}
				let dev = Device::open(path)?;
				return Ok((t, Start::App(Box::new(dev)), v));
			}
			Ok((t, Start::App(Box::new(dev)), v))
		}
		Err(e) if !may_be_in_bootloader(&e) => Err(e),
		Err(e) => match find_bootloader(models, path)? {
			Some(pid) => {
				let (t, _) = find_target(models, WL_VID, pid, None)?;
				Ok((t, Start::Bootloader, Versions::default()))
			}
			None => Err(e),
		},
	}
}

pub(super) fn check_single(t: &Target, in_bl: bool) -> Result<()> {
	let apps = blm::count_devices(WL_VID, t.app_pid)?;
	if apps > 1 {
		bail!(
			"{apps} devices with ID {WL_VID:04x}:{:04x} are connected; unplug all but the one to update",
			t.app_pid
		);
	}
	if !t.same_pid_bl() {
		let bls = blm::count_devices(t.bl_vid, t.bl_pid)?;
		if in_bl && bls != 1 {
			bail!("expected exactly one device in bootloader mode, found {bls}");
		}
		if !in_bl && bls > 0 {
			bail!(
				"a device is already in bootloader mode ({:04x}:{:04x}); unplug it or run the update for it first",
				t.bl_vid,
				t.bl_pid
			);
		}
		if in_bl && apps > 0 {
			bail!(
				"another {:04x}:{:04x} device is connected next to the one in bootloader mode; unplug it first",
				WL_VID,
				t.app_pid
			);
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::models;

	#[test]
	fn bootloader_pid_list() {
		let pids = bl_pids(models::bundled());
		assert!(pids.contains(&0xB869));
		assert!(pids.contains(&0xB882));
		assert!(!pids.contains(&0xA859));
		assert!(!pids.contains(&0xA856));
	}
}
