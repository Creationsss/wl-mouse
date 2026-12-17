use std::panic::AssertUnwindSafe;
use std::sync::mpsc;

use anyhow::{anyhow, Result};
use futures_channel::oneshot;

use crate::device::{list_devices, Device, DeviceEntry};
use crate::extras::read_profile_name;
use crate::models::{Conn, Model};

type Job = Box<dyn FnOnce(&mut Option<Device>) + Send>;

#[derive(Clone)]
pub struct Worker {
	tx: mpsc::Sender<Job>,
}

#[derive(Clone, Debug)]
pub struct DevInfo {
	pub name: String,
	pub path: String,
	pub vid: u16,
	pub pid: u16,
	pub model: Option<Model>,
	pub conn: Option<Conn>,
	pub mouse_online: bool,
	pub firmware: Option<String>,
	pub dongle_firmware: Option<String>,
	pub battery: Option<(u8, bool)>,
	pub serial: Option<String>,
	pub profile_count: u8,
	pub active_profile: u8,
	pub profile_names: Vec<String>,
	pub polling_rates: Vec<u16>,
	pub dpi_limits: (u16, u16, u16),
	pub max_stages: u8,
	pub lod_options: Vec<f32>,
	pub lod_multi_gear: bool,
	pub macros: bool,
}

impl DevInfo {
	pub fn read(dev: &Device) -> Self {
		let online = dev.mouse_online;
		let profile_count = if online {
			dev.profile_count().unwrap_or(1)
		} else {
			1
		};
		let profile_names = if online {
			(1..=profile_count)
				.map(|p| read_profile_name(dev, p).unwrap_or_default())
				.collect()
		} else {
			Vec::new()
		};
		Self {
			name: dev.name.clone(),
			path: dev.path().to_string(),
			vid: dev.vid(),
			pid: dev.pid(),
			model: dev.model().cloned(),
			conn: dev.conn(),
			mouse_online: online,
			firmware: online.then(|| dev.firmware_version().ok()).flatten(),
			dongle_firmware: (!dev.is_wired())
				.then(|| dev.dongle_firmware_version().ok())
				.flatten(),
			battery: online.then(|| dev.battery().ok().flatten()).flatten(),
			serial: online.then(|| dev.serial_number().ok()).flatten(),
			profile_count,
			active_profile: if online {
				dev.active_profile().unwrap_or(0)
			} else {
				0
			},
			profile_names,
			polling_rates: dev.polling_rates(),
			dpi_limits: dev.dpi_limits(),
			max_stages: dev.max_dpi_stages(),
			lod_options: dev.lod_options(),
			lod_multi_gear: dev.lod_multi_gear(),
			macros: !online || supports_macros(dev),
		}
	}

	pub fn keep_battery(&mut self, previous: Option<&DevInfo>) {
		if self.battery.is_some() {
			return;
		}
		self.battery = previous
			.filter(|p| (&p.path, p.vid, p.pid) == (&self.path, self.vid, self.pid))
			.and_then(|p| p.battery);
	}

	pub fn shown_battery(&self) -> Option<(u8, bool)> {
		self.battery.filter(|_| self.mouse_online)
	}

	pub fn model_name(&self) -> String {
		self.model
			.as_ref()
			.map(|m| m.model_en.clone())
			.filter(|s| !s.is_empty())
			.unwrap_or_else(|| self.name.clone())
	}

	pub fn is_wired(&self) -> bool {
		self.conn.is_some_and(|c| c.is_wired())
	}

	pub fn conn_title(&self) -> &'static str {
		conn_title(self.conn)
	}

	pub fn profile_name(&self, profile: u8) -> Option<String> {
		self.profile_names
			.get((profile as usize).checked_sub(1)?)
			.map(|n| n.trim().to_string())
			.filter(|n| !n.is_empty())
	}

	pub fn profile_label(&self, profile: u8) -> String {
		self.profile_name(profile)
			.unwrap_or_else(|| format!("Profile {profile}"))
	}
}

fn supports_macros(dev: &Device) -> bool {
	if let Some(known) = dev.macro_support.get() {
		return *known;
	}
	match crate::macros::supports_macros(dev) {
		Some(v) => *dev.macro_support.get_or_init(|| v),
		None => true,
	}
}

pub fn conn_title(conn: Option<Conn>) -> &'static str {
	match conn {
		Some(Conn::Wired) => "Wired",
		Some(Conn::Dongle8k) => "8K Dongle",
		Some(Conn::Dongle4k) => "4K Dongle",
		Some(Conn::Dongle1k) => "1K Dongle",
		None => "Unknown",
	}
}

impl Worker {
	pub fn spawn() -> Self {
		let (tx, rx) = mpsc::channel::<Job>();
		std::thread::Builder::new()
			.name("wl-mouse-io".into())
			.spawn(move || {
				let mut dev: Option<Device> = None;
				while let Ok(job) = rx.recv() {
					let res = std::panic::catch_unwind(AssertUnwindSafe(|| job(&mut dev)));
					if res.is_err() {
						dev = None;
					}
				}
			})
			.expect("cannot start the device I/O thread");
		Self { tx }
	}

	async fn run<R: Send + 'static>(
		&self,
		f: impl FnOnce(&mut Option<Device>) -> Result<R> + Send + 'static,
	) -> Result<R> {
		let (tx, rx) = oneshot::channel();
		self.tx
			.send(Box::new(move |d| {
				let _ = tx.send(f(d));
			}))
			.map_err(|_| anyhow!("the device I/O thread stopped"))?;
		rx.await
			.map_err(|_| anyhow!("the device I/O thread stopped (a request panicked)"))?
	}

	pub async fn call<R: Send + 'static>(
		&self,
		f: impl FnOnce(&Device) -> Result<R> + Send + 'static,
	) -> Result<R> {
		self.run(move |d| match d {
			Some(d) => f(d),
			None => Err(anyhow!("no device is open")),
		})
		.await
	}

	pub async fn list(&self) -> Result<Vec<DeviceEntry>> {
		self.run(|_| list_devices()).await
	}

	pub async fn open(&self, path: Option<String>) -> Result<DevInfo> {
		self.run(move |d| {
			*d = None;
			let dev = Device::open(path.as_deref())?;
			let info = DevInfo::read(&dev);
			*d = Some(dev);
			Ok(info)
		})
		.await
	}

	pub async fn info(&self) -> Result<DevInfo> {
		self.call(|d| Ok(DevInfo::read(d))).await
	}

	pub async fn close(&self) {
		let _ = self
			.run(|d| {
				*d = None;
				Ok(())
			})
			.await;
	}
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;

	pub(in crate::gui) fn info(names: &[&str]) -> DevInfo {
		DevInfo {
			name: "Mouse".into(),
			path: String::new(),
			vid: 0,
			pid: 0,
			model: None,
			conn: None,
			mouse_online: true,
			firmware: None,
			dongle_firmware: None,
			battery: None,
			serial: None,
			profile_count: names.len() as u8,
			active_profile: 1,
			profile_names: names.iter().map(|n| n.to_string()).collect(),
			polling_rates: Vec::new(),
			dpi_limits: (50, 26000, 50),
			max_stages: 8,
			lod_options: Vec::new(),
			lod_multi_gear: false,
			macros: true,
		}
	}

	#[test]
	fn missing_battery_reading_keeps_the_last_one_for_the_same_device() {
		let mut old = info(&[]);
		old.battery = Some((64, false));
		let mut new = info(&[]);
		new.keep_battery(Some(&old));
		assert_eq!(new.shown_battery(), Some((64, false)));
		new.mouse_online = false;
		assert_eq!(new.shown_battery(), None);

		let mut fresh = info(&[]);
		fresh.battery = Some((63, true));
		fresh.keep_battery(Some(&old));
		assert_eq!(fresh.battery, Some((63, true)));

		let mut other = info(&[]);
		other.pid = 1;
		other.keep_battery(Some(&old));
		assert_eq!(other.battery, None);
		other.keep_battery(None);
		assert_eq!(other.battery, None);
	}
}
