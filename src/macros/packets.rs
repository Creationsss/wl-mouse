use anyhow::{bail, Result};

use crate::protocol::{at, at_u16, base, Buf};

const PAGE_MACRO: u8 = 0x04;
const DEVICE_ID: u8 = 0x02;
const CMD_ALLOCATE: u8 = 0x01;
const CMD_DELETE: u8 = 0x02;
const CMD_WRITE: u8 = 0x03;
const CMD_RENAME: u8 = 0x06;
const CMD_SIZE: u8 = 0x81;
const CMD_READ: u8 = 0x83;
const CMD_ID_LIST: u8 = 0x85;
const CMD_NAME: u8 = 0x86;

pub(super) const MACRO_SLOTS: u16 = 4;
pub(super) const WRITE_CHUNK: usize = 51;
pub(super) const READ_CHUNK: usize = 50;
const NAME_MAX_CHARS: usize = 25;
const NAME_MAX_BYTES: usize = 56;
pub(super) const MAX_MACRO_BYTES: usize = 65535;
pub(super) const ALLOCATE_TRIES: u32 = 5;

fn put_id(buf: &mut Buf, id: u16) {
	buf[6..8].copy_from_slice(&id.to_be_bytes());
}

pub fn build_allocate(id: u16, size: u32) -> Buf {
	let mut buf = base(DEVICE_ID, 6, PAGE_MACRO, CMD_ALLOCATE);
	put_id(&mut buf, id);
	buf[8..12].copy_from_slice(&size.to_be_bytes());
	buf
}

pub fn build_delete(id: u16) -> Buf {
	let mut buf = base(DEVICE_ID, 2, PAGE_MACRO, CMD_DELETE);
	put_id(&mut buf, id);
	buf
}

pub fn build_write(id: u16, offset: u32, chunk: &[u8]) -> Buf {
	let n = chunk.len().min(WRITE_CHUNK);
	let mut buf = base(DEVICE_ID, 7 + n as u8, PAGE_MACRO, CMD_WRITE);
	put_id(&mut buf, id);
	buf[8..12].copy_from_slice(&offset.to_be_bytes());
	buf[12] = n as u8;
	buf[13..13 + n].copy_from_slice(&chunk[..n]);
	buf
}

pub fn build_rename(id: u16, name: &[u8]) -> Buf {
	let n = name.len().min(NAME_MAX_BYTES);
	let mut buf = base(DEVICE_ID, n as u8 + 2, PAGE_MACRO, CMD_RENAME);
	buf[6] = id as u8;
	buf[7] = n as u8;
	buf[8..8 + n].copy_from_slice(&name[..n]);
	buf
}

pub fn build_size(id: u16) -> Buf {
	let mut buf = base(DEVICE_ID, 6, PAGE_MACRO, CMD_SIZE);
	put_id(&mut buf, id);
	buf
}

pub fn parse_size(resp: &Buf, h: u8) -> u32 {
	u32::from_be_bytes([
		at(resp, h, 9),
		at(resp, h, 10),
		at(resp, h, 11),
		at(resp, h, 12),
	])
}

pub fn build_read(id: u16, offset: u32, n: u8) -> Buf {
	let n = n.min(READ_CHUNK as u8);
	let mut buf = base(DEVICE_ID, n + 7, PAGE_MACRO, CMD_READ);
	put_id(&mut buf, id);
	buf[8..12].copy_from_slice(&offset.to_be_bytes());
	buf[12] = n;
	buf
}

pub fn parse_read(resp: &Buf, h: u8, n: usize) -> Vec<u8> {
	(0..n.min(READ_CHUNK))
		.map(|k| at(resp, h, 14 + k))
		.collect()
}

pub fn build_id_list(count: u16) -> Buf {
	let mut buf = base(DEVICE_ID, 8, PAGE_MACRO, CMD_ID_LIST);
	put_id(&mut buf, count);
	buf
}

pub fn parse_id_list(resp: &Buf, h: u8, count: u16) -> Vec<u16> {
	(0..count as usize)
		.map(|i| at_u16(resp, h, 11 + 2 * i))
		.collect()
}

pub fn build_get_name(id: u16) -> Buf {
	let mut buf = base(DEVICE_ID, 58, PAGE_MACRO, CMD_NAME);
	buf[6] = id as u8;
	buf[7] = NAME_MAX_BYTES as u8;
	buf
}

pub fn parse_name(resp: &Buf, h: u8) -> String {
	let max = (64 + h as usize - 9).min(NAME_MAX_BYTES);
	let len = (at(resp, h, 8) as usize).min(max);
	let mut bytes: Vec<u8> = (0..len).map(|k| at(resp, h, 9 + k)).collect();
	while bytes.last() == Some(&0) {
		bytes.pop();
	}
	let (s, _) = encoding_rs::GBK.decode_without_bom_handling(&bytes);
	s.into_owned()
}

pub fn encode_name(name: &str) -> Result<Vec<u8>> {
	let name = name.trim();
	if name.is_empty() {
		bail!("macro name must not be empty");
	}
	if name.chars().count() > NAME_MAX_CHARS {
		bail!("macro name is limited to {NAME_MAX_CHARS} characters");
	}
	if name.chars().any(|c| c.is_control()) {
		bail!("macro name must not contain control characters");
	}
	let (bytes, _, had_errors) = encoding_rs::GBK.encode(name);
	if had_errors {
		bail!("macro name contains characters that cannot be stored (GBK only)");
	}
	if bytes.len() > NAME_MAX_BYTES {
		bail!(
			"macro name is too long ({} bytes, max {NAME_MAX_BYTES})",
			bytes.len()
		);
	}
	Ok(bytes.into_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn resp_with(h: u8, bytes: &[(usize, u8)]) -> Buf {
		let mut r = [0u8; 64];
		for (k, v) in bytes {
			r[k - h as usize] = *v;
		}
		r
	}

	#[test]
	fn allocate_packet() {
		let p = build_allocate(3, 0x0102);
		assert_eq!(&p[..12], &[0, 0, 2, 6, 4, 1, 0, 3, 0, 0, 1, 2]);
		assert!(p[12..].iter().all(|b| *b == 0));
	}

	#[test]
	fn delete_packet() {
		let p = build_delete(4);
		assert_eq!(&p[..8], &[0, 0, 2, 2, 4, 2, 0, 4]);
		assert!(p[8..].iter().all(|b| *b == 0));
	}

	#[test]
	fn write_packet() {
		let p = build_write(1, 51, &[2, 4, 3, 4]);
		assert_eq!(
			&p[..17],
			&[0, 0, 2, 11, 4, 3, 0, 1, 0, 0, 0, 51, 4, 2, 4, 3, 4]
		);
		assert!(p[17..].iter().all(|b| *b == 0));
		let big = [0xAAu8; 51];
		let p = build_write(2, 0, &big);
		assert_eq!(p[3], 58);
		assert_eq!(p[12], 51);
		assert_eq!(p[63], 0xAA);
	}

	#[test]
	fn rename_packet() {
		let p = build_rename(2, b"Copy");
		assert_eq!(&p[..12], &[0, 0, 2, 6, 4, 6, 2, 4, b'C', b'o', b'p', b'y']);
		assert!(p[12..].iter().all(|b| *b == 0));
	}

	#[test]
	fn size_packet_and_parse() {
		let p = build_size(2);
		assert_eq!(&p[..8], &[0, 0, 2, 6, 4, 0x81, 0, 2]);
		for h in [0u8, 1] {
			let r = resp_with(h, &[(9, 0), (10, 0), (11, 1), (12, 0x2C)]);
			assert_eq!(parse_size(&r, h), 300);
		}
	}

	#[test]
	fn read_packet_and_parse() {
		let p = build_read(1, 100, 50);
		assert_eq!(&p[..13], &[0, 0, 2, 57, 4, 0x83, 0, 1, 0, 0, 0, 100, 50]);
		assert!(p[13..].iter().all(|b| *b == 0));
		for h in [0u8, 1] {
			let mut r = [0u8; 64];
			for k in 0..50 {
				r[14 + k - h as usize] = k as u8 + 1;
			}
			let d = parse_read(&r, h, 50);
			assert_eq!(d.len(), 50);
			assert_eq!(d[0], 1);
			assert_eq!(d[49], 50);
		}
	}

	#[test]
	fn id_list_packet_and_parse() {
		let p = build_id_list(4);
		assert_eq!(&p[..8], &[0, 0, 2, 8, 4, 0x85, 0, 4]);
		let r = resp_with(1, &[(12, 1), (16, 3)]);
		assert_eq!(parse_id_list(&r, 1, 4), vec![1, 0, 3, 0]);
	}

	#[test]
	fn name_packet_and_parse() {
		let p = build_get_name(3);
		assert_eq!(&p[..8], &[0, 0, 2, 58, 4, 0x86, 3, 56]);
		assert!(p[8..].iter().all(|b| *b == 0));
		let r = resp_with(
			1,
			&[
				(8, 6),
				(9, b'A'),
				(10, b'b'),
				(11, 0xC4),
				(12, 0xE3),
				(13, 0),
				(14, 0),
			],
		);
		assert_eq!(parse_name(&r, 1), "Ab你");
		let r = resp_with(0, &[(8, 255), (9, b'x')]);
		assert_eq!(parse_name(&r, 0), "x");
	}

	#[test]
	fn name_encoding() {
		assert_eq!(encode_name("Copy").unwrap(), b"Copy");
		assert_eq!(encode_name("你").unwrap(), vec![0xC4, 0xE3]);
		assert!(encode_name("").is_err());
		assert!(encode_name("   ").is_err());
		assert!(encode_name(&"x".repeat(26)).is_err());
		assert!(encode_name(&"x".repeat(25)).is_ok());
		assert!(encode_name("emoji \u{1F600}").is_err());
	}

	#[test]
	fn chunking_offsets() {
		let data: Vec<u8> = (0..120u8).collect();
		let pkts: Vec<Buf> = data
			.chunks(WRITE_CHUNK)
			.enumerate()
			.map(|(i, c)| build_write(1, (i * WRITE_CHUNK) as u32, c))
			.collect();
		assert_eq!(pkts.len(), 3);
		assert_eq!(&pkts[1][8..13], &[0, 0, 0, 51, 51]);
		assert_eq!(&pkts[2][8..13], &[0, 0, 0, 102, 18]);
		assert_eq!(pkts[2][3], 25);
	}
}
