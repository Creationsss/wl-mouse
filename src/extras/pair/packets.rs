use clap::ValueEnum;

use crate::models::{self, Conn, Model};
use crate::protocol::{at, base, Buf};

pub type RfAddr = [u8; 4];

pub(super) fn fmt_addr(a: RfAddr) -> String {
	format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])
}

pub fn build_get_rf_addr() -> Buf {
	base(0x01, 0x04, 0x00, 0x8A)
}

pub fn build_set_rf_addr(dev_id: u8, addr: RfAddr) -> Buf {
	let mut buf = base(dev_id, 0x04, 0x00, 0x0A);
	buf[6..10].copy_from_slice(&addr);
	buf
}

pub fn build_get_dongle_rf_addr() -> Buf {
	base(0x00, 0x04, 0x00, 0xA6)
}

pub fn build_set_dongle_rf_addr(dev_id: u8, addr: RfAddr) -> Buf {
	let mut buf = base(dev_id, 0x04, 0x00, 0x26);
	buf[6..10].copy_from_slice(&addr);
	buf
}

pub fn parse_rf_addr(resp: &Buf, h: u8) -> RfAddr {
	[
		at(resp, h, 7),
		at(resp, h, 8),
		at(resp, h, 9),
		at(resp, h, 10),
	]
}

pub fn build_write_mouse_pid(dev_id: u8, vid: u16, pid: u16) -> Buf {
	let mut buf = base(dev_id, 0x06, 0x00, 0x0B);
	buf[6] = 2;
	buf[7] = 1;
	buf[8..10].copy_from_slice(&vid.to_be_bytes());
	buf[10..12].copy_from_slice(&pid.to_be_bytes());
	buf
}

pub fn build_default_c0(dev_id: u8) -> Buf {
	let mut buf = base(dev_id, 0x00, 0x00, 0x00);
	buf[6] = 0xC0;
	buf
}

pub fn build_switch_dongle_type(t: u8) -> Buf {
	let mut buf = base(0x02, 0x01, 0x00, 0x0F);
	buf[6] = t;
	buf
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum DongleType {
	#[value(name = "8k", alias = "4k")]
	K8,
	#[value(name = "1k")]
	K1,
	#[value(name = "1k-alt")]
	K1Alt,
}

impl DongleType {
	pub fn code(self) -> u8 {
		match self {
			DongleType::K8 => 3,
			DongleType::K1 => 1,
			DongleType::K1Alt => 4,
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			DongleType::K8 => "8K/4K dongle",
			DongleType::K1 => "1K dongle",
			DongleType::K1Alt => "1K dongle (373E:0065)",
		}
	}
}

pub fn dongle_type_for(model: &Model, vid: u16, pid: u16) -> Option<DongleType> {
	match model.conn_for(vid, pid)? {
		Conn::Wired => None,
		Conn::Dongle8k | Conn::Dongle4k => Some(DongleType::K8),
		Conn::Dongle1k => {
			let alt = models::hex_u16(&model.dongle_1k_alt_vid) == Some(vid)
				&& models::hex_u16(&model.dongle_1k_alt_pid) == Some(pid);
			Some(if alt {
				DongleType::K1Alt
			} else {
				DongleType::K1
			})
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;
	fn model_with(f: impl FnOnce(&mut Model)) -> Model {
		let mut m = Model::default();
		f(&mut m);
		m
	}

	#[test]
	fn pairing_packets_match_hub() {
		assert_eq!(build_get_rf_addr()[2..7], [1, 4, 0, 0x8A, 0]);
		assert_eq!(
			build_set_rf_addr(1, [10, 20, 30, 40])[2..11],
			[1, 4, 0, 0x0A, 10, 20, 30, 40, 0]
		);
		assert_eq!(build_get_dongle_rf_addr()[2..7], [0, 4, 0, 0xA6, 0]);
		assert_eq!(
			build_set_dongle_rf_addr(2, [1, 2, 3, 4])[2..11],
			[2, 4, 0, 0x26, 1, 2, 3, 4, 0]
		);
		assert_eq!(
			build_write_mouse_pid(0, 0x36A7, 0xA869)[2..13],
			[0, 6, 0, 0x0B, 2, 1, 0x36, 0xA7, 0xA8, 0x69, 0]
		);
		assert_eq!(build_default_c0(1)[2..8], [1, 0, 0, 0, 0xC0, 0]);
		assert_eq!(build_default_c0(0)[2..8], [0, 0, 0, 0, 0xC0, 0]);
		assert_eq!(build_switch_dongle_type(3)[2..8], [2, 1, 0, 0x0F, 3, 0]);
		for h in [0u8, 1] {
			let r = resp(h, &[(6, 0x8A), (7, 9), (8, 8), (9, 7), (10, 6)]);
			assert_eq!(parse_rf_addr(&r, h), [9, 8, 7, 6]);
		}
		assert_eq!(DongleType::K8.code(), 3);
		assert_eq!(DongleType::K1.code(), 1);
		assert_eq!(DongleType::K1Alt.code(), 4);
	}

	#[test]
	fn dongle_type_detection() {
		let m = model_with(|m| {
			m.pid_wired = "A869".into();
			m.dongle_8k = "A868".into();
			m.dongle_1k = "A882".into();
			m.dongle_1k_alt_vid = "373E".into();
			m.dongle_1k_alt_pid = "0065".into();
		});
		assert_eq!(dongle_type_for(&m, 0x36A7, 0xA868), Some(DongleType::K8));
		assert_eq!(dongle_type_for(&m, 0x36A7, 0xA882), Some(DongleType::K1));
		assert_eq!(dongle_type_for(&m, 0x373E, 0x0065), Some(DongleType::K1Alt));
		assert_eq!(dongle_type_for(&m, 0x36A7, 0xA869), None);
		assert_eq!(dongle_type_for(&m, 0x36A7, 0xA856), None);
	}
}
