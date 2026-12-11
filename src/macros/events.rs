use anyhow::{bail, Result};

use crate::keys;

const OP_MOUSE: u8 = 0x01;
const OP_KEY_DOWN: u8 = 0x02;
const OP_KEY_UP: u8 = 0x03;
const OP_MOD_DOWN: u8 = 0x09;
const OP_MOD_UP: u8 = 0x0A;
const OP_WHEEL: u8 = 0x10;
const OP_DELAY8: u8 = 0x20;
const OP_DELAY16: u8 = 0x21;
const OP_DELAY24: u8 = 0x22;
const OP_DELAY32: u8 = 0x23;

pub(super) const MOUSE_BITS: &[(u8, &str)] = &[
	(0x01, "left"),
	(0x02, "right"),
	(0x04, "middle"),
	(0x08, "back"),
	(0x10, "forward"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
	KeyDown(u8),
	KeyUp(u8),
	ModDown(u8),
	ModUp(u8),
	MouseDown(u8),
	MouseUp(u8),
	Wheel(bool),
	Delay(u32),
}

impl Event {
	pub fn token(&self) -> String {
		match self {
			Event::KeyDown(u) => format!("+{}", keys::key_name(*u)),
			Event::KeyUp(u) => format!("-{}", keys::key_name(*u)),
			Event::ModDown(b) => format!("+{}", keys::modifier_long(*b).unwrap_or("?")),
			Event::ModUp(b) => format!("-{}", keys::modifier_long(*b).unwrap_or("?")),
			Event::MouseDown(b) => format!("+mouse:{}", mouse_name(*b)),
			Event::MouseUp(b) => format!("-mouse:{}", mouse_name(*b)),
			Event::Wheel(true) => "wheel:up".to_string(),
			Event::Wheel(false) => "wheel:down".to_string(),
			Event::Delay(ms) => format!("{ms}ms"),
		}
	}
}

fn mouse_name(bit: u8) -> &'static str {
	MOUSE_BITS
		.iter()
		.find(|(b, _)| *b == bit)
		.map(|(_, n)| *n)
		.unwrap_or("?")
}

pub fn encode_events(events: &[Event]) -> Result<Vec<u8>> {
	let mut out = Vec::new();
	let mut held = 0u8;
	for ev in events {
		match *ev {
			Event::KeyDown(u) => out.extend([OP_KEY_DOWN, u]),
			Event::KeyUp(u) => out.extend([OP_KEY_UP, u]),
			Event::ModDown(b) => out.extend([OP_MOD_DOWN, b]),
			Event::ModUp(b) => out.extend([OP_MOD_UP, b]),
			Event::MouseDown(b) => {
				if held & b != 0 {
					bail!("{} is pressed twice without release", ev.token());
				}
				held |= b;
				out.extend([OP_MOUSE, held]);
			}
			Event::MouseUp(b) => {
				if held & b == 0 {
					bail!("{} without a matching press", ev.token());
				}
				held &= !b;
				out.extend([OP_MOUSE, held]);
			}
			Event::Wheel(up) => out.extend([OP_WHEEL, if up { 0x01 } else { 0xFF }]),
			Event::Delay(ms) => {
				let b = ms.to_be_bytes();
				match ms {
					0..=0xFF => out.extend([OP_DELAY8, b[3]]),
					0x100..=0xFFFF => out.extend([OP_DELAY16, b[2], b[3]]),
					0x1_0000..=0xFF_FFFF => out.extend([OP_DELAY24, b[1], b[2], b[3]]),
					_ => out.extend([OP_DELAY32, b[0], b[1], b[2], b[3]]),
				}
			}
		}
	}
	Ok(out)
}

pub fn decode_events(data: &[u8]) -> Result<Vec<Event>> {
	let mut out = Vec::new();
	let mut held = 0u8;
	let mut i = 0usize;
	while i < data.len() {
		let op = data[i];
		let len = match op {
			OP_MOUSE | OP_KEY_DOWN | OP_KEY_UP | OP_MOD_DOWN | OP_MOD_UP | OP_WHEEL | OP_DELAY8 => {
				2
			}
			OP_DELAY16 => 3,
			OP_DELAY24 => 4,
			OP_DELAY32 => 5,
			_ => bail!("unknown macro opcode {op:#04x} at offset {i}"),
		};
		if i + len > data.len() {
			bail!("truncated macro event at offset {i}");
		}
		let a = &data[i + 1..i + len];
		let ev = match op {
			OP_KEY_DOWN => Event::KeyDown(a[0]),
			OP_KEY_UP => Event::KeyUp(a[0]),
			OP_MOD_DOWN | OP_MOD_UP => {
				if !a[0].is_power_of_two() {
					bail!("invalid modifier mask {:#04x} at offset {i}", a[0]);
				}
				if op == OP_MOD_DOWN {
					Event::ModDown(a[0])
				} else {
					Event::ModUp(a[0])
				}
			}
			OP_MOUSE => {
				let v = a[0];
				let pressed = v & !held;
				let released = held & !v;
				let ev = match (pressed, released) {
					(p, 0) if MOUSE_BITS.iter().any(|(b, _)| *b == p) => Event::MouseDown(p),
					(0, r) if MOUSE_BITS.iter().any(|(b, _)| *b == r) => Event::MouseUp(r),
					_ => bail!("invalid mouse state {v:#04x} at offset {i}"),
				};
				held = v;
				ev
			}
			OP_WHEEL => match a[0] {
				0x01 => Event::Wheel(true),
				0xFF => Event::Wheel(false),
				v => bail!("invalid wheel value {v:#04x} at offset {i}"),
			},
			_ => Event::Delay(a.iter().fold(0u32, |acc, b| (acc << 8) | *b as u32)),
		};
		out.push(ev);
		i += len;
	}
	Ok(out)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn decode_rejects_bad_streams() {
		assert!(decode_events(&[0x05, 0x01]).is_err());
		assert!(decode_events(&[0x02]).is_err());
		assert!(decode_events(&[0x21, 0x01]).is_err());
		assert!(decode_events(&[0x09, 0x03]).is_err());
		assert!(decode_events(&[0x10, 0x02]).is_err());
		assert!(decode_events(&[0x01, 0x03]).is_err());
		assert!(decode_events(&[0x01, 0x00]).is_err());
		assert!(decode_events(&[0x01, 0x20]).is_err());
		assert_eq!(decode_events(&[]).unwrap(), vec![]);
	}
}
