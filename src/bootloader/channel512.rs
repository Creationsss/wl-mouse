use std::time::Instant;

use anyhow::{bail, Result};

use super::{
	ack512, chunk_addr, echo512, feature512_offset, is_bl_version, open_512_node,
	parse512_bl_version, parse_app_version, pkt512_app_version, pkt512_bl_version, pkt512_enter_bl,
	pkt512_erase, pkt512_exit_bl, pkt512_program, pkt512_verify, progress, sleep_ms, sleep_us,
	Pkt512, BL_CMD_PROGRAM512, BL_CMD_VERIFY512, ERASE_TIMEOUT, FEATURE512, HID_IO_RETRIES,
	PACKET_ATTEMPTS, PROGRAM512_CHUNK, REREADS,
};
use crate::consts::*;
use crate::types::Delays;

pub struct Bl512 {
	dev: hidapi::HidDevice,
}

impl Bl512 {
	pub fn open(vid: u16, pid: u16) -> Result<Self> {
		Ok(Self {
			dev: open_512_node(vid, pid)?,
		})
	}

	pub fn send(&self, p: &Pkt512) -> Result<()> {
		let mut buf = [0u8; FEATURE512 + 1];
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

	pub fn read(&self) -> Result<Pkt512> {
		let mut last = None;
		for _ in 0..HID_IO_RETRIES {
			let mut buf = [0u8; FEATURE512 + 1];
			buf[0] = REPORT_ID;
			match self.dev.get_feature_report(&mut buf) {
				Ok(n) if n >= 16 => {
					let mut out = [0u8; FEATURE512];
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

	pub fn enter_bl(&self, dev: u8) {
		for _ in 0..3 {
			let _ = self.send(&pkt512_enter_bl(dev));
			sleep_ms(100);
		}
	}

	pub fn bl_version(&self, dev: u8) -> Option<[u8; 4]> {
		self.send(&pkt512_bl_version(dev)).ok()?;
		sleep_ms(100);
		parse512_bl_version(&self.read().ok()?)
	}

	pub fn strict_bl(&self, dev: u8) -> Option<[u8; 4]> {
		self.bl_version(dev).filter(|v| is_bl_version(*v))
	}

	pub fn app_version(&self, dev: u8) -> Option<[u8; 4]> {
		self.send(&pkt512_app_version(dev)).ok()?;
		sleep_ms(100);
		parse_app_version(&self.read().ok()?)
	}

	pub fn exit_bl(&self, dev: u8) {
		let _ = self.send(&pkt512_exit_bl(dev));
	}

	pub fn erase(&self, dev: u8) -> Result<()> {
		let p = pkt512_erase(dev);
		self.send(&p)?;
		sleep_ms(200);
		let started = Instant::now();
		while started.elapsed() < ERASE_TIMEOUT {
			if let Ok(r) = self.read() {
				if ack512(&r, BL_CMD_ERASE) {
					return Ok(());
				}
			}
			sleep_ms(50);
		}
		bail!("512-byte bootloader did not acknowledge erase of MCU {dev}")
	}

	fn transact(&self, p: &Pkt512, cmd: u8, delay_us: u64, echo_of: &Pkt512) -> Option<Pkt512> {
		if self.send(p).is_err() {
			sleep_ms(20);
			return None;
		}
		sleep_us(delay_us);
		for c in 1..=REREADS {
			if let Ok(r) = self.read() {
				if ack512(&r, cmd) && echo512(echo_of, &r) {
					return Some(r);
				}
			}
			if c < REREADS {
				sleep_us(c as u64 * 1000);
			}
		}
		None
	}

	pub fn program(&self, dev: u8, base: u32, data: &[u8], delays: &Delays) -> Result<()> {
		let total = data.len().div_ceil(PROGRAM512_CHUNK);
		for (i, chunk) in data.chunks(PROGRAM512_CHUNK).enumerate() {
			let addr = chunk_addr(base, i, PROGRAM512_CHUNK)?;
			let p = pkt512_program(dev, addr, chunk);
			let ok = (0..PACKET_ATTEMPTS).any(|attempt| {
				let us = delays.program * 1000 + attempt as u64 * 1000;
				self.transact(&p, BL_CMD_PROGRAM512, us, &p).is_some()
			});
			if !ok {
				crate::elog!();
				bail!("programming failed at {addr:#010x} after {PACKET_ATTEMPTS} attempts");
			}
			progress("Programming", i + 1, total);
		}
		Ok(())
	}

	pub fn verify(&self, dev: u8, base: u32, data: &[u8], delays: &Delays) -> Result<()> {
		let total = data.len().div_ceil(PROGRAM512_CHUNK);
		let mut readback: Vec<u8> = Vec::with_capacity(data.len());
		for (i, chunk) in data.chunks(PROGRAM512_CHUNK).enumerate() {
			let addr = chunk_addr(base, i, PROGRAM512_CHUNK)?;
			let expect = pkt512_program(dev, addr, chunk);
			let p = pkt512_verify(dev, addr, chunk.len());
			let got = (0..PACKET_ATTEMPTS).find_map(|attempt| {
				let us = delays.verify * 1000 + attempt as u64 * 1000;
				self.transact(&p, BL_CMD_VERIFY512, us, &expect)
			});
			let Some(r) = got else {
				crate::elog!();
				bail!("verify failed at {addr:#010x} after {PACKET_ATTEMPTS} attempts");
			};
			let o = feature512_offset(&r);
			readback.extend(r[12 + o..12 + o + chunk.len()].iter().map(|b| b ^ XOR_KEY));
			progress("Verifying", i + 1, total);
		}
		if readback != data {
			bail!("verify failed: read-back image differs from firmware file");
		}
		Ok(())
	}
}
