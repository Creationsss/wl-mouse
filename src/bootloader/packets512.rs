use super::{
	parse_bl_version, status_ok, Pkt512, APP_CMD_VERSION, BL_CMD_PROGRAM512, BL_CMD_VERIFY512,
	FEATURE512, PROGRAM512_CHUNK,
};
use crate::consts::*;

pub fn feature512_offset(resp: &[u8]) -> usize {
	if resp.len() < 8 || resp[4] == BL_PAGE {
		0
	} else if resp[5] == BL_PAGE {
		1
	} else {
		0
	}
}

pub fn status_ok512(resp: &[u8]) -> bool {
	let o = feature512_offset(resp);
	status_ok(resp[o]) || status_ok(resp[1 + o])
}

pub fn ack512(resp: &[u8], cmd: u8) -> bool {
	let o = feature512_offset(resp);
	resp[4 + o] == BL_PAGE && resp[5 + o] == cmd && status_ok512(resp)
}

pub fn echo512(program: &Pkt512, resp: &[u8]) -> bool {
	let o = feature512_offset(resp);
	let len = u16::from_be_bytes([program[6], program[7]]) as usize;
	if len == 0 || resp.len() < 12 + o + len {
		return false;
	}
	(8..12).all(|k| resp[k + o] == program[k]) && (12..12 + len).all(|k| resp[k + o] == program[k])
}

pub fn pkt512_enter_bl(dev: u8) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = 1;
	p[6] = BL_PAGE;
	p
}

pub fn pkt512_bl_version(dev: u8) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = 6;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_GET_VER;
	p
}

pub fn pkt512_erase(dev: u8) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = 8;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_ERASE;
	p
}

pub fn pkt512_program(dev: u8, addr: u32, chunk: &[u8]) -> Pkt512 {
	assert!(!chunk.is_empty() && chunk.len() <= PROGRAM512_CHUNK);
	let s = chunk.len();
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = ((s + 5) & 0xFF) as u8;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_PROGRAM512;
	p[6..8].copy_from_slice(&(s as u16).to_be_bytes());
	p[8..12].copy_from_slice(&addr.to_be_bytes());
	for (j, b) in chunk.iter().enumerate() {
		p[12 + j] = b ^ XOR_KEY;
	}
	p
}

pub fn pkt512_verify(dev: u8, addr: u32, len: usize) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = (len & 0xFF) as u8;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_VERIFY512;
	p[6..8].copy_from_slice(&(len as u16).to_be_bytes());
	p[8..12].copy_from_slice(&addr.to_be_bytes());
	p
}

pub fn pkt512_exit_bl(dev: u8) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = 1;
	p[4] = BL_PAGE;
	p[5] = BL_CMD_EXIT;
	p[6] = 0x01;
	p
}

pub fn pkt512_app_version(dev: u8) -> Pkt512 {
	let mut p = [0u8; FEATURE512];
	p[2] = dev;
	p[3] = 0x10;
	p[5] = APP_CMD_VERSION;
	p
}

pub fn parse512_bl_version(resp: &[u8]) -> Option<[u8; 4]> {
	parse_bl_version(resp).map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::bootloader::chunk_addr;

	fn bytes(p: &[u8], n: usize) -> Vec<u8> {
		p[..n].to_vec()
	}

	fn hub_512_packets(data: &[u8], base: u32) -> Vec<Vec<u8>> {
		let n = 496usize;
		let mut out = Vec::new();
		let mut a = 0usize;
		while a < data.len() {
			let s = (data.len() - a).min(n);
			let mut c = vec![0u8; n + 12];
			c[2] = 0;
			c[3] = ((s + 5) & 255) as u8;
			c[4] = 176;
			c[5] = 13;
			c[6] = (s >> 8) as u8;
			c[7] = (s & 255) as u8;
			c[8..12].copy_from_slice(&(base + a as u32).to_be_bytes());
			c[12..12 + s].copy_from_slice(&data[a..a + s]);
			let mut f = vec![0u8; 513];
			f[1..s + 13].copy_from_slice(&c[..s + 12]);
			for x in f.iter_mut().skip(13).take(s) {
				*x ^= 85;
			}
			out.push(f[1..].to_vec());
			a += s;
		}
		out
	}

	#[test]
	fn program512_matches_hub_builder() {
		for len in [1usize, 495, 496, 497, 1500] {
			let data: Vec<u8> = (0..len).map(|i| (i * 13 + 1) as u8).collect();
			let base = 0x0801_1000;
			let hub = hub_512_packets(&data, base);
			let ours: Vec<Vec<u8>> = data
				.chunks(PROGRAM512_CHUNK)
				.enumerate()
				.map(|(i, c)| {
					let mut p = pkt512_program(3, chunk_addr(base, i, 496).unwrap(), c);
					p[2] = 0;
					p.to_vec()
				})
				.collect();
			assert_eq!(ours, hub, "len {len}");
		}
		let p = pkt512_program(3, 0x0801_1000, &[0xAA; 496]);
		assert_eq!(
			bytes(&p, 13),
			[0, 0, 3, 0xF5, 0xB0, 0x0D, 0x01, 0xF0, 0x08, 0x01, 0x10, 0x00, 0xFF]
		);
		assert_eq!(p[507], 0xFF);
		assert_eq!(p[508], 0);
	}

	#[test]
	fn other_512_packets() {
		assert_eq!(bytes(&pkt512_enter_bl(3), 8), [0, 0, 3, 1, 0, 0, 0xB0, 0]);
		assert_eq!(
			bytes(&pkt512_bl_version(3), 8),
			[0, 0, 3, 6, 0xB0, 0x80, 0, 0]
		);
		assert_eq!(bytes(&pkt512_erase(3), 8), [0, 0, 3, 8, 0xB0, 1, 0, 0]);
		assert_eq!(bytes(&pkt512_exit_bl(3), 8), [0, 0, 3, 1, 0xB0, 4, 1, 0]);
		assert_eq!(
			bytes(&pkt512_app_version(3), 8),
			[0, 0, 3, 0x10, 0, 0x81, 0, 0]
		);
		assert_eq!(
			bytes(&pkt512_verify(3, 0x0801_1000, 300), 12),
			[0, 0, 3, 0x2C, 0xB0, 0x8E, 0x01, 0x2C, 0x08, 0x01, 0x10, 0x00]
		);
	}

	#[test]
	fn ack_and_echo_512() {
		let prog = pkt512_program(3, 0x0801_1000, &[1, 2, 3]);
		let mut r = prog;
		r[0] = 0xA1;
		assert!(ack512(&r, BL_CMD_PROGRAM512));
		assert!(echo512(&prog, &r));
		assert!(!ack512(&r, BL_CMD_VERIFY512));
		let mut shifted = [0u8; FEATURE512];
		shifted[1..].copy_from_slice(&prog[..511]);
		shifted[1] = 0x02;
		assert_eq!(feature512_offset(&shifted), 1);
		assert!(ack512(&shifted, BL_CMD_PROGRAM512));
		assert!(echo512(&prog, &shifted));
		r[13] ^= 1;
		assert!(!echo512(&prog, &r));
		let mut v = [0u8; FEATURE512];
		v[4] = 0xB0;
		v[5] = 0x80;
		v[0] = 0xA1;
		v[8..12].copy_from_slice(&[0xB2, 0, 0, 1]);
		assert_eq!(parse512_bl_version(&v), Some([0xB2, 0, 0, 1]));
	}
}
