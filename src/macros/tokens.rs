use anyhow::{bail, Result};

use super::events::*;
use crate::keys;

fn mouse_bit(name: &str) -> Option<u8> {
	let n = name.trim().to_ascii_lowercase();
	let n = match n.as_str() {
		"l" => "left",
		"r" => "right",
		"m" | "wheel" => "middle",
		"backward" | "mouse4" => "back",
		"fwd" | "mouse5" => "forward",
		other => other,
	};
	MOUSE_BITS.iter().find(|(_, nm)| *nm == n).map(|(b, _)| *b)
}

fn target_events(target: &str) -> Result<(Event, Event)> {
	let lower = target.trim().to_ascii_lowercase();
	if let Some(m) = lower.strip_prefix("mouse:") {
		return match mouse_bit(m) {
			Some(b) => Ok((Event::MouseDown(b), Event::MouseUp(b))),
			None => bail!("unknown mouse button '{m}' (left, right, middle, back, forward)"),
		};
	}
	if let Some(b) = keys::modifier_bit(&lower) {
		return Ok((Event::ModDown(b), Event::ModUp(b)));
	}
	match keys::key_usage(&lower) {
		Some(u) if (0xE0..=0xE7).contains(&u) => {
			let b = 1u8 << (u - 0xE0);
			Ok((Event::ModDown(b), Event::ModUp(b)))
		}
		Some(u) => Ok((Event::KeyDown(u), Event::KeyUp(u))),
		None => bail!("unknown key '{target}'"),
	}
}

fn parse_delay(tok: &str) -> Option<Result<u32>> {
	let lower = tok.to_ascii_lowercase();
	let (num, scale) = match lower.strip_suffix("ms") {
		Some(n) => (n, 1.0),
		None => (lower.strip_suffix('s')?, 1000.0),
	};
	if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
		return None;
	}
	let value: f64 = match num.parse() {
		Ok(v) => v,
		Err(_) => return Some(Err(anyhow::anyhow!("invalid delay '{tok}'"))),
	};
	let ms = (value * scale).round();
	if ms > u32::MAX as f64 {
		return Some(Err(anyhow::anyhow!(
			"delay '{tok}' out of range (0ms-{}ms)",
			u32::MAX
		)));
	}
	Some(Ok(ms as u32))
}

pub fn parse_tokens(tokens: &[String]) -> Result<Vec<Event>> {
	let mut out = Vec::new();
	for raw in tokens {
		let tok = raw.trim();
		if tok.is_empty() {
			continue;
		}
		if let Some(d) = parse_delay(tok) {
			out.push(Event::Delay(d?));
			continue;
		}
		let lower = tok.to_ascii_lowercase();
		if let Some(dir) = lower.strip_prefix("wheel:") {
			out.push(match dir {
				"up" => Event::Wheel(true),
				"down" => Event::Wheel(false),
				_ => bail!("invalid wheel event '{tok}' (wheel:up or wheel:down)"),
			});
			continue;
		}
		if let Some(t) = lower.strip_prefix("press:") {
			let (d, u) = target_events(t)?;
			out.push(d);
			out.push(u);
			continue;
		}
		let (down, target) = if let Some(t) = lower.strip_prefix("down:") {
			(true, t)
		} else if let Some(t) = lower.strip_prefix("up:") {
			(false, t)
		} else if let Some(t) = tok.strip_prefix('+') {
			(true, t)
		} else if let Some(t) = tok.strip_prefix('-') {
			(false, t)
		} else {
			bail!("invalid event '{tok}' (expected +key, -key, wheel:up, 50ms, press:key, ...)");
		};
		if target.is_empty() {
			bail!("invalid event '{tok}'");
		}
		let (d, u) = target_events(target)?;
		out.push(if down { d } else { u });
	}
	if out.is_empty() {
		bail!("a macro needs at least one event");
	}
	Ok(out)
}

pub(super) fn unbalanced(events: &[Event]) -> Vec<String> {
	let mut keys_held: Vec<u8> = Vec::new();
	let mut mods = 0u8;
	let mut mouse = 0u8;
	for ev in events {
		match *ev {
			Event::KeyDown(u) => {
				if !keys_held.contains(&u) {
					keys_held.push(u);
				}
			}
			Event::KeyUp(u) => keys_held.retain(|k| *k != u),
			Event::ModDown(b) => mods |= b,
			Event::ModUp(b) => mods &= !b,
			Event::MouseDown(b) => mouse |= b,
			Event::MouseUp(b) => mouse &= !b,
			_ => {}
		}
	}
	let mut out: Vec<String> = keys_held.iter().map(|u| keys::key_name(*u)).collect();
	out.extend(
		keys::modifier_bits()
			.filter(|b| mods & b != 0)
			.filter_map(keys::modifier_long)
			.map(str::to_string),
	);
	out.extend(
		MOUSE_BITS
			.iter()
			.filter(|(b, _)| mouse & b != 0)
			.map(|(_, n)| format!("mouse:{n}")),
	);
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	fn toks(s: &str) -> Vec<String> {
		s.split_whitespace().map(str::to_string).collect()
	}

	#[test]
	fn event_encoding_matches_hub() {
		let ev = parse_tokens(&toks(
			"+lctrl +c 10ms -c -lctrl +mouse:left +mouse:right -mouse:left -mouse:right wheel:up wheel:down 300ms 70000ms 20000000ms",
		))
		.unwrap();
		let bytes = encode_events(&ev).unwrap();
		assert_eq!(
			bytes,
			vec![
				0x09, 0x01, 0x02, 6, 0x20, 10, 0x03, 6, 0x0A, 0x01, 0x01, 0x01, 0x01, 0x03, 0x01,
				0x02, 0x01, 0x00, 0x10, 0x01, 0x10, 0xFF, 0x21, 0x01, 0x2C, 0x22, 0x01, 0x11, 0x70,
				0x23, 0x01, 0x31, 0x2D, 0x00,
			]
		);
		assert_eq!(decode_events(&bytes).unwrap(), ev);
	}

	#[test]
	fn token_round_trip() {
		let src = "+lshift +a -a -lshift 5ms +mouse:back -mouse:back +f13 -f13 +kp0 -kp0 +minus -minus +0x00 -0x00 +rwin -rwin wheel:down 1ms 256ms 65536ms 4294967295ms";
		let ev = parse_tokens(&toks(src)).unwrap();
		let shown: Vec<String> = ev.iter().map(Event::token).collect();
		assert_eq!(shown.join(" "), src);
		let bytes = encode_events(&ev).unwrap();
		let back = decode_events(&bytes).unwrap();
		assert_eq!(back, ev);
		let again: Vec<String> = back.iter().map(Event::token).collect();
		assert_eq!(parse_tokens(&again).unwrap(), ev);
	}

	#[test]
	fn token_aliases() {
		assert_eq!(
			parse_tokens(&toks("press:a")).unwrap(),
			vec![Event::KeyDown(4), Event::KeyUp(4)]
		);
		assert_eq!(
			parse_tokens(&toks("down:ctrl up:ctrl")).unwrap(),
			vec![Event::ModDown(1), Event::ModUp(1)]
		);
		assert_eq!(
			parse_tokens(&toks("press:mouse:middle")).unwrap(),
			vec![Event::MouseDown(4), Event::MouseUp(4)]
		);
		assert_eq!(
			parse_tokens(&toks("+0xe1")).unwrap(),
			vec![Event::ModDown(2)]
		);
		assert_eq!(
			parse_tokens(&toks("1.5s")).unwrap(),
			vec![Event::Delay(1500)]
		);
		assert_eq!(parse_tokens(&toks("+S")).unwrap(), vec![Event::KeyDown(22)]);
		assert_eq!(parse_tokens(&toks("0ms")).unwrap(), vec![Event::Delay(0)]);
		assert_eq!(decode_events(&[0x20, 0]).unwrap()[0].token(), "0ms");
	}

	#[test]
	fn token_errors() {
		for bad in [
			"+",
			"a",
			"wheel:left",
			"+mouse:thumb",
			"+nokey",
			"4294967296ms",
			"press:",
		] {
			assert!(parse_tokens(&toks(bad)).is_err(), "{bad}");
		}
		assert!(parse_tokens(&[]).is_err());
		let twice = parse_tokens(&toks("+mouse:left +mouse:left")).unwrap();
		assert!(encode_events(&twice).is_err());
		let orphan = parse_tokens(&toks("-mouse:left")).unwrap();
		assert!(encode_events(&orphan).is_err());
	}

	#[test]
	fn unbalanced_detection() {
		let ev = parse_tokens(&toks("+a +lctrl +mouse:left -a")).unwrap();
		assert_eq!(unbalanced(&ev), vec!["lctrl", "mouse:left"]);
		let ev = parse_tokens(&toks("press:a press:lalt")).unwrap();
		assert!(unbalanced(&ev).is_empty());
	}
}
