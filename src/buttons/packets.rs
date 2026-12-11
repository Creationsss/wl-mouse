use crate::protocol::{at, base, Buf};

const PAGE_BUTTON: u8 = 0x03;
const CMD_SET: u8 = 0x00;
const CMD_GET: u8 = 0x80;
pub(super) const MOUSE_DEVICE_ID: u8 = 0x02;
pub(super) const GET_DATA_LEN: u8 = 10;
pub(super) const DOUBLE_CLICK: [u8; 5] = [1, 1, 2, 0, 100];

pub fn build_set_button(device_id: u8, profile: u8, button: u8, kind: u8, data: &[u8]) -> Buf {
	let mut buf = base(device_id, 5 + data.len() as u8, PAGE_BUTTON, CMD_SET);
	buf[6] = profile;
	buf[7] = button;
	buf[8] = 0;
	buf[9] = kind;
	buf[10] = data.len() as u8;
	buf[11..11 + data.len()].copy_from_slice(data);
	buf
}

pub fn build_get_button(device_id: u8, profile: u8, button: u8) -> Buf {
	let mut buf = base(device_id, 5 + GET_DATA_LEN, PAGE_BUTTON, CMD_GET);
	buf[6] = profile;
	buf[7] = button;
	buf[8] = 0;
	buf[9] = 0xFF;
	buf[10] = GET_DATA_LEN;
	buf
}

pub fn parse_button(resp: &Buf, h: u8) -> (u8, Vec<u8>) {
	let kind = at(resp, h, 10);
	let max = (GET_DATA_LEN as usize).min(64 + h as usize - 12);
	let len = (at(resp, h, 11) as usize).min(max);
	let data = (0..len).map(|i| at(resp, h, 12 + i)).collect();
	(kind, data)
}

pub fn build_get_receiver_eid() -> Buf {
	base(0x01, 8, 0x00, 0x95)
}

pub fn parse_receiver_eid(resp: &Buf, h: u8) -> u8 {
	match at(resp, h, 7) {
		0xFF => 0,
		v => v,
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::buttons::action::Action;

	fn resp_with(h: u8, bytes: &[(usize, u8)]) -> Buf {
		let mut r = [0u8; 64];
		for (k, v) in bytes {
			r[k - h as usize] = *v;
		}
		r
	}

	#[test]
	fn set_button_packet_matches_hub() {
		let p = build_set_button(2, 1, 4, 4, &[0x01, 0x06]);
		assert_eq!(&p[..13], &[0, 0, 2, 7, 3, 0, 1, 4, 0, 4, 2, 1, 6]);
		assert!(p[13..].iter().all(|b| *b == 0));
		let p = build_set_button(2, 2, 1, 0, &[]);
		assert_eq!(&p[..11], &[0, 0, 2, 5, 3, 0, 2, 1, 0, 0, 0]);
		let p = build_set_button(0, 1, 50, 14, &[3]);
		assert_eq!(&p[..12], &[0, 0, 0, 6, 3, 0, 1, 50, 0, 14, 1, 3]);
	}

	#[test]
	fn get_button_packet_matches_hub() {
		let p = build_get_button(2, 3, 5);
		assert_eq!(&p[..11], &[0, 0, 2, 15, 3, 0x80, 3, 5, 0, 0xFF, 10]);
		assert!(p[11..].iter().all(|b| *b == 0));
	}

	#[test]
	fn parse_button_response() {
		for h in [0u8, 1] {
			let r = resp_with(h, &[(10, 4), (11, 2), (12, 0x05), (13, 0x1d)]);
			let (k, d) = parse_button(&r, h);
			assert_eq!((k, d.clone()), (4, vec![5, 0x1d]));
			assert_eq!(Action::decode(k, &d).to_string(), "key:ctrl+alt+z");
		}
		let r = resp_with(1, &[(10, 1), (11, 200), (12, 1)]);
		let (_, d) = parse_button(&r, 1);
		assert_eq!(d.len(), 10);
	}

	#[test]
	fn receiver_eid_packet_and_parse() {
		let p = build_get_receiver_eid();
		assert_eq!(&p[..6], &[0, 0, 1, 8, 0, 0x95]);
		let mut r = [0u8; 64];
		r[5] = 0x95;
		r[6] = 1;
		assert_eq!(parse_receiver_eid(&r, 1), 1);
		let mut r = [0u8; 64];
		r[6] = 0x95;
		r[7] = 0xFF;
		assert_eq!(parse_receiver_eid(&r, 0), 0);
	}
}
