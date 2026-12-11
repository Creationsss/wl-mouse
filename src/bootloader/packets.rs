use super::{Pkt, APP_CMD_VERSION, BL_STATUS_HARD_FAIL, PROGRAM_CHUNK};
use crate::consts::*;

pub fn status_ok(s: u8) -> bool {
	s == BL_STATUS_OK || s == BL_STATUS_OK2
}

pub fn fmt_bl_version(v: [u8; 4]) -> String {
	format!("{:x}.{:02x}.{:02x}.{:02x}", v[0], v[1], v[2], v[3])
}

pub fn fmt_app_version(v: [u8; 4]) -> String {
	format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])
}

pub fn is_bl_version(v: [u8; 4]) -> bool {
	v[0] >> 4 == 0x0B
}

fn rk(resp: &[u8], h: usize, k: usize) -> u8 {
	resp.get(k + 1 - h).copied().unwrap_or(0)
}

pub fn pkt_enter_bl(dev: u8) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = 1;
	p[6] = BL_PAGE;
	p
}

pub fn pkt_exit_bl(dev: u8) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = 1;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_EXIT;
	p[6] = BL_PAGE;
	p
}

pub fn pkt_exit_normal(dev: u8) -> Pkt {
	let mut p = pkt_exit_bl(dev);
	p[6] = 0x01;
	p
}

pub fn pkt_bl_version(dev: u8) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = 6;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_GET_VER;
	p
}

pub fn pkt_erase(dev: u8) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = 8;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_ERASE;
	p
}

pub fn pkt_program(dev: u8, addr: u32, chunk: &[u8]) -> Pkt {
	assert!(!chunk.is_empty() && chunk.len() <= PROGRAM_CHUNK);
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = chunk.len() as u8 + 5;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_PROGRAM;
	p[6] = chunk.len() as u8;
	p[7..11].copy_from_slice(&addr.to_be_bytes());
	p[11..11 + chunk.len()].copy_from_slice(chunk);
	for b in p[11..].iter_mut() {
		*b ^= XOR_KEY;
	}
	p
}

pub fn pkt_verify(dev: u8, addr: u32) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = PROGRAM_CHUNK as u8;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_VERIFY;
	p[6] = PROGRAM_CHUNK as u8;
	p[7..11].copy_from_slice(&addr.to_be_bytes());
	p
}

pub fn pkt_app_version(dev: u8) -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = dev;
	p[3] = 0x10;
	p[5] = APP_CMD_VERSION;
	p
}

pub fn pkt_default_device() -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = 2;
	p[3] = 2;
	p[6] = 0xC0;
	p[7] = 1;
	p
}

pub fn pkt_default_huan_dongle() -> Pkt {
	let mut p = [0u8; REPORT_SIZE];
	p[2] = 0;
	p[3] = 2;
	p[6] = 0xC0;
	p[7] = 2;
	p
}

pub fn parse_bl_version(resp: &[u8]) -> Option<(usize, [u8; 4])> {
	for h in [1usize, 0] {
		if status_ok(rk(resp, h, 0))
			&& rk(resp, h, 4) == BL_PAGE
			&& rk(resp, h, 5) == BL_CMD_GET_VER
		{
			return Some((
				h,
				[
					rk(resp, h, 8),
					rk(resp, h, 9),
					rk(resp, h, 10),
					rk(resp, h, 11),
				],
			));
		}
	}
	None
}

pub fn parse_app_version(resp: &[u8]) -> Option<[u8; 4]> {
	let get = |i: usize| resp.get(i).copied().unwrap_or(0);
	let v = if get(6) == APP_CMD_VERSION && status_ok(get(1)) {
		[get(7), get(8), get(9), get(10)]
	} else if get(5) == APP_CMD_VERSION && status_ok(get(0)) {
		[get(6), get(7), get(8), get(9)]
	} else {
		return None;
	};
	(v != [0; 4]).then_some(v)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ack {
	Done,
	Pending,
	Resend,
	Fatal(u8),
}

pub fn echo_matches(req: &Pkt, resp: &[u8], h: usize, len: usize) -> bool {
	(7..11).all(|k| rk(resp, h, k) == req[k]) && (11..11 + len).all(|k| rk(resp, h, k) == req[k])
}

pub fn classify(req: &Pkt, resp: &[u8], h: usize, echo_of: Option<&Pkt>) -> Ack {
	let s = rk(resp, h, 0);
	if s == BL_STATUS_HARD_FAIL {
		return Ack::Fatal(s);
	}
	if status_ok(s) {
		let header = rk(resp, h, 4) == BL_PAGE && rk(resp, h, 5) == req[5];
		let echo = match echo_of {
			Some(p) => echo_matches(p, resp, h, p[6] as usize),
			None => true,
		};
		if header && echo {
			return Ack::Done;
		}
		return Ack::Resend;
	}
	if s > BL_STATUS_OK {
		Ack::Resend
	} else {
		Ack::Pending
	}
}

pub fn verify_payload(resp: &[u8], h: usize, len: usize) -> Vec<u8> {
	(0..len).map(|j| rk(resp, h, 11 + j) ^ XOR_KEY).collect()
}

#[cfg(test)]
mod tests;
