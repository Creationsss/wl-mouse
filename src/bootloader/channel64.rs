use std::time::Instant;

use anyhow::{bail, Result};

use super::{
	chunk_addr, classify, is_bl_version, open_cmd_node, parse_app_version, parse_bl_version,
	pkt_app_version, pkt_bl_version, pkt_enter_bl, pkt_erase, pkt_exit_bl, pkt_exit_normal,
	pkt_program, pkt_verify, progress, sleep_ms, sleep_us, verify_payload, Ack, Pkt, ERASE_TIMEOUT,
	HID_IO_RETRIES, MAX_CACHE, PACKET_ATTEMPTS, PROGRAM_CHUNK, REREADS,
};
use crate::consts::*;
use crate::types::Delays;

pub struct Bl {
	dev: hidapi::HidDevice,
	h: usize,
}

impl Bl {
	pub fn open(vid: u16, pid: u16) -> Result<Self> {
		Ok(Self {
			dev: open_cmd_node(vid, pid)?,
			h: 1,
		})
	}

	pub fn send(&self, p: &Pkt) -> Result<()> {
		let mut buf = [0u8; REPORT_SIZE + 1];
		buf[0] = REPORT_ID;
		buf[1..].copy_from_slice(p);
		let mut last = None;
		for _ in 0..HID_IO_RETRIES {
			match self.dev.send_feature_report(&buf) {
				Ok(()) => return Ok(()),
				Err(e) => {
					last = Some(e);
					sleep_ms(20);
				}
			}
		}
		Err(last
			.map(anyhow::Error::from)
			.unwrap_or_else(|| anyhow::anyhow!("send failed")))
	}

	pub fn read(&self) -> Result<Pkt> {
		let mut last = None;
		for _ in 0..HID_IO_RETRIES {
			let mut buf = [0u8; REPORT_SIZE + 1];
			buf[0] = REPORT_ID;
			match self.dev.get_feature_report(&mut buf) {
				Ok(n) if n >= 2 => {
					let mut out = [0u8; REPORT_SIZE];
					out.copy_from_slice(&buf[1..]);
					return Ok(out);
				}
				Ok(n) => last = Some(anyhow::anyhow!("short feature report ({n} bytes)")),
				Err(e) => last = Some(e.into()),
			}
			sleep_ms(20);
		}
		Err(last.unwrap_or_else(|| anyhow::anyhow!("read failed")))
	}

	fn send_quiet(&self, p: &Pkt) {
		let _ = self.send(p);
	}

	pub fn bl_version(&mut self, dev: u8) -> Option<[u8; 4]> {
		self.send(&pkt_bl_version(dev)).ok()?;
		sleep_ms(100);
		let r = self.read().ok()?;
		let (h, v) = parse_bl_version(&r)?;
		self.h = h;
		Some(v)
	}

	pub fn strict_bl(&mut self, dev: u8) -> Option<[u8; 4]> {
		self.bl_version(dev).filter(|v| is_bl_version(*v))
	}

	pub fn app_version(&self, dev: u8) -> Option<[u8; 4]> {
		self.send(&pkt_app_version(dev)).ok()?;
		sleep_ms(100);
		parse_app_version(&self.read().ok()?)
	}

	pub fn enter_bl(&self, dev: u8) {
		self.send_quiet(&pkt_enter_bl(dev));
	}

	pub fn exit_bl(&self, dev: u8) {
		self.send_quiet(&pkt_exit_bl(dev));
	}

	pub fn exit_normal(&self, dev: u8) {
		self.send_quiet(&pkt_exit_normal(dev));
	}

	pub fn erase(&self, dev: u8) -> Result<()> {
		let p = pkt_erase(dev);
		let started = Instant::now();
		while started.elapsed() < ERASE_TIMEOUT {
			if self.send(&p).is_err() {
				sleep_ms(200);
				continue;
			}
			sleep_ms(100);
			for _ in 0..REREADS {
				if let Ok(r) = self.read() {
					match classify(&p, &r, self.h, None) {
						Ack::Done => return Ok(()),
						Ack::Fatal(s) => bail!("bootloader rejected erase (status {s:#04x})"),
						_ => {}
					}
				}
				sleep_ms(30);
			}
		}
		bail!("bootloader did not acknowledge erase of MCU {dev} within {ERASE_TIMEOUT:?}")
	}

	fn transact(&self, p: &Pkt, delay_us: u64, echo_of: Option<&Pkt>) -> Result<Option<Pkt>> {
		let reread_ms = delay_us.div_ceil(1000).max(1);
		sleep_us(delay_us);
		if self.send(p).is_err() {
			return Ok(None);
		}
		sleep_us(delay_us);
		for i in 0..REREADS {
			if let Ok(r) = self.read() {
				match classify(p, &r, self.h, echo_of) {
					Ack::Done => return Ok(Some(r)),
					Ack::Fatal(s) => bail!(
						"bootloader reported a hard failure (status {s:#04x}) at {:#010x}",
						u32::from_be_bytes([p[7], p[8], p[9], p[10]])
					),
					Ack::Resend => return Ok(None),
					Ack::Pending => {}
				}
			}
			if echo_of.is_some() && p[5] == BL_CMD_VERIFY {
				sleep_us((i as u64 + 1) * 1000);
			} else {
				sleep_ms(reread_ms);
			}
		}
		Ok(None)
	}

	pub fn program(&self, dev: u8, base: u32, data: &[u8], delays: &Delays) -> Result<()> {
		let total = data.len().div_ceil(PROGRAM_CHUNK);
		let mut cache = MAX_CACHE;
		for (i, chunk) in data.chunks(PROGRAM_CHUNK).enumerate() {
			let addr = chunk_addr(base, i, PROGRAM_CHUNK)?;
			let p = pkt_program(dev, addr, chunk);
			let ms = if cache > PROGRAM_CHUNK as i32 {
				cache -= PROGRAM_CHUNK as i32;
				delays.program
			} else {
				cache = MAX_CACHE;
				delays.program_4k.max(1)
			};
			let mut ok = false;
			for attempt in 0..PACKET_ATTEMPTS {
				let us = ms * 1000 + attempt as u64 * 500;
				if self.transact(&p, us, Some(&p))?.is_some() {
					ok = true;
					break;
				}
			}
			if !ok {
				crate::elog!();
				bail!("programming failed at {addr:#010x} after {PACKET_ATTEMPTS} attempts");
			}
			progress("Programming", i + 1, total);
		}
		Ok(())
	}

	pub fn verify(&self, dev: u8, base: u32, data: &[u8], delays: &Delays) -> Result<()> {
		let total = data.len().div_ceil(PROGRAM_CHUNK);
		let mut readback: Vec<u8> = Vec::with_capacity(data.len());
		for (i, chunk) in data.chunks(PROGRAM_CHUNK).enumerate() {
			let addr = chunk_addr(base, i, PROGRAM_CHUNK)?;
			let expect = pkt_program(dev, addr, chunk);
			let p = pkt_verify(dev, addr);
			let mut got = None;
			for attempt in 0..PACKET_ATTEMPTS {
				let us = delays.verify * 1000 + attempt as u64 * 500;
				if let Some(r) = self.transact(&p, us, Some(&expect))? {
					got = Some(r);
					break;
				}
			}
			let Some(r) = got else {
				crate::elog!();
				bail!("verify failed at {addr:#010x} after {PACKET_ATTEMPTS} attempts");
			};
			readback.extend(verify_payload(&r, self.h, chunk.len()));
			progress("Verifying", i + 1, total);
		}
		if readback != data {
			bail!("verify failed: read-back image differs from firmware file");
		}
		Ok(())
	}
}
