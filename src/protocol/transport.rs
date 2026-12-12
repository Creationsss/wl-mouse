use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use super::*;
use crate::demo::DemoMouse;

pub enum Backend {
	Hid(hidapi::HidDevice),
	Demo(Arc<Mutex<DemoMouse>>),
}

impl Backend {
	pub fn is_demo(&self) -> bool {
		matches!(self, Backend::Demo(_))
	}
}

pub struct HidTransport<'a> {
	device: &'a Backend,
	pub hid_index: u8,
	lock_key: Option<&'a str>,
}

impl<'a> HidTransport<'a> {
	pub fn new(device: &'a Backend) -> Self {
		Self {
			device,
			hid_index: 1,
			lock_key: None,
		}
	}

	pub fn with_lock(mut self, key: &'a str) -> Self {
		self.lock_key = Some(key);
		self
	}

	fn status(&self, resp: &Buf) -> u8 {
		resp[1 - self.hid_index as usize]
	}

	fn echo_matches(&self, data: &Buf, resp: &Buf) -> bool {
		let h = self.hid_index as usize;
		resp[5 - h] == data[4] && resp[6 - h] == data[5]
	}

	fn pause(&self, ms: u64) {
		if !self.device.is_demo() {
			sleep_ms(ms);
		}
	}

	pub fn raw_send(&self, data: &Buf) -> Result<()> {
		let device = match self.device {
			Backend::Hid(d) => d,
			Backend::Demo(sim) => {
				crate::demo::lock(sim).send(data);
				return Ok(());
			}
		};
		let mut buf = [0u8; REPORT_SIZE + 1];
		buf[0] = REPORT_ID;
		buf[1..].copy_from_slice(data);
		let mut last = None;
		for _ in 0..HID_IO_RETRIES {
			match device.send_feature_report(&buf) {
				Ok(()) => return Ok(()),
				Err(e) => {
					last = Some(e);
					sleep_ms(50);
				}
			}
		}
		Err(last
			.map(anyhow::Error::from)
			.unwrap_or_else(|| anyhow::anyhow!("send failed")))
	}

	pub fn raw_recv(&self) -> Result<Buf> {
		let device = match self.device {
			Backend::Hid(d) => d,
			Backend::Demo(sim) => return Ok(crate::demo::lock(sim).recv()),
		};
		let mut last = None;
		for _ in 0..HID_IO_RETRIES {
			let mut buf = [0u8; REPORT_SIZE + 1];
			buf[0] = REPORT_ID;
			match device.get_feature_report(&mut buf) {
				Ok(n) if n >= 2 => {
					let mut out = [0u8; REPORT_SIZE];
					out.copy_from_slice(&buf[1..]);
					return Ok(out);
				}
				Ok(n) => last = Some(anyhow::anyhow!("short feature report ({n} bytes)")),
				Err(e) => last = Some(e.into()),
			}
			sleep_ms(50);
		}
		Err(last.unwrap_or_else(|| anyhow::anyhow!("receive failed")))
	}

	pub fn send_and_recv(&self, data: &Buf) -> Result<Buf> {
		self.send_and_recv_delay(data, first_read_delay(data))
	}

	pub fn send_and_recv_delay(&self, data: &Buf, first_delay_ms: u64) -> Result<Buf> {
		self.send_and_recv_opts(data, first_delay_ms, MAX_SENDS)
	}

	pub fn send_and_recv_opts(
		&self,
		data: &Buf,
		first_delay_ms: u64,
		max_sends: u32,
	) -> Result<Buf> {
		let _guard = match self.lock_key {
			Some(k) => Some(crate::lock::device_lock(k)?),
			None => None,
		};
		let started = Instant::now();
		let mut last_status = 0u8;
		let mut warned = false;

		for _ in 0..max_sends.max(1) {
			self.raw_send(data)?;
			self.pause(first_delay_ms);
			let mut resp = self.raw_recv()?;
			let mut rereads = 0u32;
			loop {
				let s = self.status(&resp);
				last_status = s;
				if is_ok(s) && self.echo_matches(data, &resp) {
					return Ok(resp);
				}
				if is_ok(s) || s > STATUS_OK {
					self.pause(COMMON_DELAY_MS);
					break;
				}
				let limit = if s == 0 { 3 } else { 30 };
				if rereads >= limit {
					break;
				}
				if s == STATUS_PENDING && !warned && started.elapsed() > Duration::from_secs(1) {
					crate::elog!("Waiting for the mouse to respond...");
					warned = true;
				}
				self.pause(COMMON_DELAY_MS);
				resp = self.raw_recv()?;
				rereads += 1;
			}
		}

		match last_status {
			STATUS_PENDING => {
				bail!("no response from mouse (asleep, switched off or out of range)")
			}
			STATUS_UNSUPPORTED => Err(Unsupported {
				page: data[4],
				cmd: data[5],
			}
			.into()),
			s => bail!(
				"no valid response from device (status {s:#04x}, page {:#04x} cmd {:#04x})",
				data[4],
				data[5]
			),
		}
	}

	pub fn detect_hid_index(&mut self, device_id: u8) -> Result<bool> {
		let cmd = build_get_firmware(device_id);
		for _ in 0..3 {
			self.raw_send(&cmd)?;
			self.pause(200);
			let resp = self.raw_recv()?;
			if is_ok(resp[0]) {
				self.hid_index = 1;
				return Ok(resp[5] == 0x81);
			}
			if is_ok(resp[1]) {
				self.hid_index = 0;
				return Ok(resp[6] == 0x81);
			}
			if resp[0] == STATUS_PENDING || resp[1] == STATUS_PENDING {
				self.hid_index = if resp[0] == STATUS_PENDING { 1 } else { 0 };
				return Ok(false);
			}
		}
		self.hid_index = 1;
		Ok(false)
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
	pub page: u8,
	pub cmd: u8,
}

impl std::fmt::Display for Unsupported {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(
			f,
			"command not supported by this device or firmware (page {:#04x} cmd {:#04x})",
			self.page, self.cmd
		)
	}
}

impl std::error::Error for Unsupported {}

pub fn is_unsupported(e: &anyhow::Error) -> bool {
	e.chain().any(|c| c.downcast_ref::<Unsupported>().is_some())
}
