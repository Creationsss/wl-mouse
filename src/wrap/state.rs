use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::fields::empty_values;
use super::process::Owner;
use crate::device::{Device, ProfileSnapshot, Snapshot};
use crate::lock::sanitize;

pub(super) const STATE_KIND: &str = "wl-mouse-wrap-state";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct WrapState {
	pub(super) kind: String,
	pub(super) vid: u16,
	pub(super) pid: u16,
	pub(super) path: String,
	pub(super) serial: Option<String>,
	pub(super) profile: u8,
	#[serde(default)]
	pub(super) dirty: bool,
	pub(super) original: ProfileSnapshot,
	pub(super) owners: Vec<Owner>,
}

impl WrapState {
	pub(super) fn new(key: &DevKey, profile: u8) -> Self {
		WrapState {
			kind: STATE_KIND.into(),
			vid: key.vid,
			pid: key.pid,
			path: key.path.clone(),
			serial: key.serial.clone(),
			profile,
			dirty: false,
			original: empty_values(profile),
			owners: Vec::new(),
		}
	}

	pub(super) fn merge_original(&mut self, cur: &ProfileSnapshot) {
		let o = &mut self.original;
		o.polling_rate = o.polling_rate.or(cur.polling_rate);
		if o.dpi.is_none() {
			o.dpi.clone_from(&cur.dpi);
		}
		o.lod = o.lod.or(cur.lod);
		o.debounce = o.debounce.or(cur.debounce);
		o.hyper_mode = o.hyper_mode.or(cur.hyper_mode);
		o.turbo_mode = o.turbo_mode.or(cur.turbo_mode);
	}

	pub(super) fn add_owner(&mut self, o: Owner) {
		if !self.owners.iter().any(|x| x.pid == o.pid) {
			self.owners.push(o);
		}
	}

	pub(super) fn release(&mut self, pid: u32, alive: impl Fn(&Owner) -> bool) -> bool {
		self.owners.retain(|o| o.pid != pid && alive(o));
		self.owners.is_empty()
	}

	pub(super) fn key(&self) -> DevKey {
		DevKey {
			path: self.path.clone(),
			vid: self.vid,
			pid: self.pid,
			serial: self.serial.clone(),
		}
	}

	pub(super) fn matches(&self, key: &DevKey) -> bool {
		self.vid == key.vid
			&& self.pid == key.pid
			&& match (&self.serial, &key.serial) {
				(Some(a), Some(b)) => a == b,
				_ => true,
			}
	}
}

pub(super) fn state_file(dir: &Path, dev_path: &str) -> PathBuf {
	dir.join(format!("wrap-state-{}.json", sanitize(dev_path)))
}

pub(super) fn state_lock(dev_path: &str) -> Result<crate::lock::LockGuard> {
	crate::lock::named_lock(&format!("wrap-{dev_path}"))
}

pub(super) fn load_state(file: &Path) -> Result<Option<WrapState>> {
	match std::fs::read(file) {
		Ok(bytes) => serde_json::from_slice(&bytes)
			.map(Some)
			.with_context(|| format!("cannot parse {}", file.display())),
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
		Err(e) => Err(anyhow::Error::new(e).context(format!("cannot read {}", file.display()))),
	}
}

pub(super) fn save_state(file: &Path, st: &WrapState) -> Result<()> {
	crate::lock::write_private(file, &serde_json::to_vec_pretty(st)?)
}

pub(super) fn state_files(dir: &Path) -> Vec<PathBuf> {
	let Ok(rd) = std::fs::read_dir(dir) else {
		return Vec::new();
	};
	let mut v: Vec<PathBuf> = rd
		.filter_map(|e| e.ok().map(|e| e.path()))
		.filter(|p| {
			p.file_name()
				.and_then(|n| n.to_str())
				.is_some_and(|n| n.starts_with("wrap-state-") && n.ends_with(".json"))
		})
		.collect();
	v.sort();
	v
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DevKey {
	pub(super) path: String,
	pub(super) vid: u16,
	pub(super) pid: u16,
	pub(super) serial: Option<String>,
}

pub(super) fn reopen(key: &DevKey) -> Result<Device> {
	if let Ok(dev) = Device::open(Some(&key.path)) {
		if dev.vid() == key.vid
			&& dev.pid() == key.pid
			&& (key.serial.is_none() || dev.serial_number().ok() == key.serial)
		{
			return Ok(dev);
		}
	}
	Snapshot {
		vid: key.vid,
		pid: key.pid,
		serial: key.serial.clone(),
		active_profile: 0,
		profiles: Vec::new(),
	}
	.reopen()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::wrap::restore::{detect_format, Loaded};

	fn key() -> DevKey {
		DevKey {
			path: "/dev/hidraw3".into(),
			vid: 0x36a7,
			pid: 0xa887,
			serial: Some("ABC".into()),
		}
	}

	#[test]
	fn state_round_trip() {
		let dir = std::env::temp_dir().join(format!("wl-mouse-wrap-test-{}", std::process::id()));
		let file = state_file(&dir, "/dev/hidraw3");
		assert!(file
			.file_name()
			.unwrap()
			.to_str()
			.unwrap()
			.starts_with("wrap-state-_dev_hidraw3"));
		let mut st = WrapState::new(&key(), 2);
		let mut cur = empty_values(2);
		cur.polling_rate = Some(1000);
		cur.dpi = Some((1, vec![(800, 800)]));
		cur.lod = Some((1.0, 1));
		st.merge_original(&cur);
		st.add_owner(Owner {
			pid: 42,
			start: Some(7),
		});
		save_state(&file, &st).unwrap();
		assert_eq!(load_state(&file).unwrap(), Some(st.clone()));
		assert_eq!(state_files(&dir), vec![file.clone()]);
		match detect_format(&std::fs::read(&file).unwrap()).unwrap() {
			Loaded::Wrap(s) => assert_eq!(s, st),
			_ => panic!("wrong format"),
		}
		std::fs::remove_file(&file).unwrap();
		assert_eq!(load_state(&file).unwrap(), None);
		let _ = std::fs::remove_dir(&dir);
	}

	#[test]
	fn ref_counting() {
		let mut st = WrapState::new(&key(), 1);
		let mut first = empty_values(1);
		first.polling_rate = Some(1000);
		st.merge_original(&first);
		st.add_owner(Owner {
			pid: 10,
			start: None,
		});
		let mut second = empty_values(1);
		second.polling_rate = Some(8000);
		second.debounce = Some(4);
		st.merge_original(&second);
		st.add_owner(Owner {
			pid: 11,
			start: None,
		});
		st.add_owner(Owner {
			pid: 11,
			start: None,
		});
		assert_eq!(st.owners.len(), 2);
		assert_eq!(st.original.polling_rate, Some(1000));
		assert_eq!(st.original.debounce, Some(4));
		assert!(!st.release(10, |_| true));
		assert!(st.release(11, |_| true));
		let mut st2 = WrapState::new(&key(), 1);
		st2.add_owner(Owner {
			pid: 10,
			start: None,
		});
		st2.add_owner(Owner {
			pid: 99,
			start: None,
		});
		assert!(st2.release(10, |o| o.pid != 99));
	}

	#[test]
	fn state_matching() {
		let st = WrapState::new(&key(), 1);
		assert!(st.matches(&key()));
		let mut k = key();
		k.serial = None;
		assert!(st.matches(&k));
		k.serial = Some("XYZ".into());
		assert!(!st.matches(&k));
		let mut k = key();
		k.pid = 1;
		assert!(!st.matches(&k));
	}
}
