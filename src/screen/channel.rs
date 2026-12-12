use std::time::Duration;

use anyhow::{bail, Result};

use super::descriptor::{parse_report_descriptor, read_descriptor, siblings, unique_paths};
use super::packets::{lcd_value, STD_SIZE, WIDE_SIZE};
use crate::device::Device;
use crate::protocol::{is_ok, Buf, STATUS_OK};

pub(super) const COMMON_DELAY_MS: u64 = 30;

pub(super) fn sleep_ms(ms: u64) {
	if ms > 0 {
		std::thread::sleep(Duration::from_millis(ms));
	}
}

fn find_lcd512(dev: &Device) -> Result<Option<(hidapi::HidDevice, String)>> {
	if dev.is_demo() {
		return Ok(None);
	}
	let api = crate::demo::hid_api()?;
	let sibs = siblings(&api, dev.vid(), dev.pid(), dev.path());
	for p in unique_paths(&sibs) {
		if p == dev.path() {
			continue;
		}
		let Some(d) = read_descriptor(&api, &p) else {
			continue;
		};
		if !parse_report_descriptor(&d).has_feature_size(WIDE_SIZE) {
			continue;
		}
		let c = std::ffi::CString::new(p.as_str())?;
		let h = api
			.open_path(&c)
			.map_err(|e| crate::device::permission_hint(&e, &p))?;
		return Ok(Some((h, p)));
	}
	Ok(None)
}

pub(super) struct Lcd<'a> {
	dev: &'a Device,
	pub(super) wide: Option<(hidapi::HidDevice, String)>,
}

impl<'a> Lcd<'a> {
	pub(super) fn std(dev: &'a Device) -> Self {
		Self { dev, wide: None }
	}

	pub(super) fn open(dev: &'a Device) -> Result<Self> {
		Ok(Self {
			dev,
			wide: find_lcd512(dev)?,
		})
	}

	pub(super) fn size(&self) -> usize {
		if self.wide.is_some() {
			WIDE_SIZE
		} else {
			STD_SIZE
		}
	}

	pub(super) fn key(&self) -> &str {
		match &self.wide {
			Some((_, p)) => p,
			None => self.dev.path(),
		}
	}

	fn send(&self, pkt: &[u8]) -> Result<()> {
		match &self.wide {
			None => {
				let mut b: Buf = [0u8; STD_SIZE];
				let n = pkt.len().min(STD_SIZE);
				b[..n].copy_from_slice(&pkt[..n]);
				self.dev.transport().raw_send(&b)
			}
			Some((hid, _)) => {
				let mut buf = vec![0u8; WIDE_SIZE + 1];
				let n = pkt.len().min(WIDE_SIZE);
				buf[1..1 + n].copy_from_slice(&pkt[..n]);
				let mut last = None;
				for _ in 0..3 {
					match hid.send_feature_report(&buf) {
						Ok(()) => return Ok(()),
						Err(e) => last = Some(e),
					}
					sleep_ms(50);
				}
				Err(last
					.map(anyhow::Error::from)
					.unwrap_or_else(|| anyhow::anyhow!("send failed")))
			}
		}
	}

	fn recv(&self) -> Result<Vec<u8>> {
		match &self.wide {
			None => Ok(self.dev.transport().raw_recv()?.to_vec()),
			Some((hid, _)) => {
				let mut last = None;
				for _ in 0..3 {
					let mut buf = vec![0u8; WIDE_SIZE + 1];
					match hid.get_feature_report(&mut buf) {
						Ok(n) if n >= 2 => return Ok(buf[1..].to_vec()),
						Ok(n) => last = Some(anyhow::anyhow!("short feature report ({n} bytes)")),
						Err(e) => last = Some(e.into()),
					}
					sleep_ms(50);
				}
				Err(last.unwrap_or_else(|| anyhow::anyhow!("receive failed")))
			}
		}
	}

	fn status(&self, r: &[u8]) -> u8 {
		r[1 - self.dev.h() as usize]
	}

	pub(super) fn exchange(
		&self,
		pkt: &[u8],
		first_ms: u64,
		delay_ms: u64,
		rereads: u32,
	) -> Result<Vec<u8>> {
		self.send(pkt)?;
		sleep_ms(first_ms);
		let mut r = self.recv()?;
		if is_ok(self.status(&r)) {
			return Ok(r);
		}
		for _ in 0..5 {
			if self.status(&r) <= STATUS_OK {
				for _ in 0..rereads {
					sleep_ms(delay_ms);
					r = self.recv()?;
					if is_ok(self.status(&r)) {
						return Ok(r);
					}
				}
			}
			sleep_ms(delay_ms);
			self.send(pkt)?;
			sleep_ms(delay_ms);
			r = self.recv()?;
			if is_ok(self.status(&r)) {
				return Ok(r);
			}
		}
		bail!(
			"no valid response from dongle (status {:#04x}, page {:#04x} cmd {:#04x})",
			self.status(&r),
			pkt[4],
			pkt[5]
		)
	}

	pub(super) fn query(&self, pkt: &[u8]) -> Result<Vec<u8>> {
		let _g = crate::lock::device_lock(self.key())?;
		self.exchange(pkt, COMMON_DELAY_MS, COMMON_DELAY_MS, 30)
	}

	pub(super) fn query_lenient(&self, pkt: &[u8]) -> Result<()> {
		let _g = crate::lock::device_lock(self.key())?;
		self.exchange_lenient(pkt)
	}

	pub(super) fn exchange_lenient(&self, pkt: &[u8]) -> Result<()> {
		self.send(pkt)?;
		sleep_ms(COMMON_DELAY_MS);
		let r = self.recv()?;
		let s = self.status(&r);
		if !is_ok(s) {
			crate::elog!(
				"Warning: dongle answered status {s:#04x} to page {:#04x} cmd {:#04x}",
				pkt[4],
				pkt[5]
			);
		}
		Ok(())
	}

	pub(super) fn get_value(&self, pkt: &[u8]) -> Result<u8> {
		let r = self.query(pkt)?;
		Ok(lcd_value(&r, self.dev.h()))
	}
}
