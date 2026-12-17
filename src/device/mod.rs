use anyhow::{bail, Result};

use crate::models::{self, Conn, Model};
use crate::protocol::*;

mod discovery;
mod limits;
mod settings;
mod snapshot;

pub use discovery::*;
pub use snapshot::*;

pub struct Device {
	hid: Backend,
	pub name: String,
	vid: u16,
	pid: u16,
	path: String,
	hid_index: u8,
	model: Option<Model>,
	conn: Option<Conn>,
	pub mouse_online: bool,
	#[cfg(feature = "gui")]
	pub(crate) macro_support: std::sync::OnceLock<bool>,
}

impl Device {
	pub fn open(path: Option<&str>) -> Result<Self> {
		let entry = match path {
			Some(p) => find_entry(p)?,
			None => detect_device()?,
		};
		Self::open_entry(entry)
	}

	pub fn open_entry(entry: DeviceEntry) -> Result<Self> {
		if let Some(sim) = crate::demo::shared_for(&entry.path) {
			return Self::from_backend(Backend::Demo(sim), entry);
		}
		let api = crate::demo::hid_api()?;
		let cpath = std::ffi::CString::new(entry.path.as_str())?;
		let hid = api
			.open_path(&cpath)
			.map_err(|e| permission_hint(&e, &entry.path))?;
		Self::from_backend(Backend::Hid(hid), entry)
	}

	pub(crate) fn from_backend(hid: Backend, entry: DeviceEntry) -> Result<Self> {
		let cands = models::candidates(models::bundled(), entry.vid, entry.pid);
		let mut dev = Device {
			hid,
			name: entry.name,
			vid: entry.vid,
			pid: entry.pid,
			path: entry.path,
			hid_index: 1,
			model: (cands.len() == 1).then(|| cands[0].0.clone()),
			conn: entry.connection,
			mouse_online: true,
			#[cfg(feature = "gui")]
			macro_support: std::sync::OnceLock::new(),
		};

		let wired = dev.is_wired();
		{
			let _guard = crate::lock::device_lock(&dev.path)?;
			let mut t = HidTransport::new(&dev.hid);
			t.detect_hid_index(if wired { 0x02 } else { 0x00 })?;
			dev.hid_index = t.hid_index;
		}
		if !wired {
			dev.mouse_online = dev.probe_mouse();
		}

		if cands.len() > 1 {
			dev.resolve_shared_dongle(&cands);
		}
		Ok(dev)
	}

	fn probe_mouse(&self) -> bool {
		let t = self.transport();
		match t.send_and_recv_opts(&build_get_firmware(0x02), 200, 1) {
			Ok(r) => parse_firmware(&r, self.hid_index) != "0.0.0.0",
			Err(_) => false,
		}
	}

	fn resolve_shared_dongle(&mut self, cands: &[(&Model, Conn)]) {
		let Ok(resp) = self.transport().send_and_recv(&build_get_paired_pid()) else {
			return;
		};
		let (_, paired) = parse_paired_pid(&resp, self.hid_index);
		if let Some((m, c)) = cands.iter().find(|(m, _)| m.wired_pid() == Some(paired)) {
			self.model = Some((*m).clone());
			self.conn = Some(*c);
			self.name = format!("{} ({})", m.model_en, c.label());
		}
	}

	pub fn transport(&self) -> HidTransport<'_> {
		let mut t = HidTransport::new(&self.hid).with_lock(&self.path);
		t.hid_index = self.hid_index;
		t
	}

	pub fn query(&self, data: &Buf) -> Result<Buf> {
		self.transport().send_and_recv(data)
	}

	pub fn query_delay(&self, data: &Buf, first_delay_ms: u64) -> Result<Buf> {
		self.transport().send_and_recv_delay(data, first_delay_ms)
	}

	pub fn send_only(&self, data: &Buf) -> Result<()> {
		let _guard = crate::lock::device_lock(&self.path)?;
		self.transport().raw_send(data)
	}

	pub fn is_demo(&self) -> bool {
		self.hid.is_demo()
	}

	pub fn h(&self) -> u8 {
		self.hid_index
	}

	pub fn pid(&self) -> u16 {
		self.pid
	}

	pub fn vid(&self) -> u16 {
		self.vid
	}

	pub fn path(&self) -> &str {
		&self.path
	}

	pub fn model(&self) -> Option<&Model> {
		self.model.as_ref()
	}

	pub fn conn(&self) -> Option<Conn> {
		self.conn
	}

	pub fn is_wired(&self) -> bool {
		self.conn.is_none_or(|c| c.is_wired())
	}

	pub fn require_mouse(&self) -> Result<()> {
		if self.mouse_online || self.probe_mouse() {
			return Ok(());
		}
		bail!("the mouse is not connected to the dongle (switched off, asleep or out of range)")
	}

	pub fn factory_reset(&self) -> Result<()> {
		self.send_only(&build_factory_reset())?;
		std::thread::sleep(std::time::Duration::from_millis(500));
		if !self.is_wired() {
			std::thread::sleep(std::time::Duration::from_millis(500));
			let light_dev = self
				.model
				.as_ref()
				.map(|m| m.light_device_id())
				.unwrap_or(1);
			self.send_only(&build_reset_dongle_defaults(light_dev))?;
			std::thread::sleep(std::time::Duration::from_millis(200));
			self.send_only(&build_reset_receiver())?;
		}
		Ok(())
	}

	pub fn enter_bootloader(&self, device_id: u8) {
		let _ = self.send_only(&build_enter_bl(device_id));
	}
}
