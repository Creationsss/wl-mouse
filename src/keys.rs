const NAMED_KEYS: &[(u8, &str)] = &[
	(40, "enter"),
	(41, "esc"),
	(42, "backspace"),
	(43, "tab"),
	(44, "space"),
	(45, "minus"),
	(46, "equal"),
	(47, "lbracket"),
	(48, "rbracket"),
	(49, "backslash"),
	(50, "nonus-hash"),
	(51, "semicolon"),
	(52, "quote"),
	(53, "grave"),
	(54, "comma"),
	(55, "period"),
	(56, "slash"),
	(57, "capslock"),
	(70, "printscreen"),
	(71, "scrolllock"),
	(72, "pause"),
	(73, "insert"),
	(74, "home"),
	(75, "pageup"),
	(76, "delete"),
	(77, "end"),
	(78, "pagedown"),
	(79, "right"),
	(80, "left"),
	(81, "down"),
	(82, "up"),
	(83, "numlock"),
	(84, "kp-slash"),
	(85, "kp-asterisk"),
	(86, "kp-minus"),
	(87, "kp-plus"),
	(88, "kp-enter"),
	(99, "kp-period"),
	(100, "nonus-backslash"),
	(101, "menu"),
];

const KEY_ALIASES: &[(&str, u8)] = &[
	("return", 40),
	("escape", 41),
	("bksp", 42),
	("-", 45),
	("=", 46),
	("[", 47),
	("]", 48),
	("\\", 49),
	(";", 51),
	("'", 52),
	("`", 53),
	(",", 54),
	(".", 55),
	("dot", 55),
	("/", 56),
	("caps", 57),
	("prtsc", 70),
	("print", 70),
	("ins", 73),
	("pgup", 75),
	("del", 76),
	("pgdn", 78),
	("kp/", 84),
	("kp*", 85),
	("kp-", 86),
	("kp+", 87),
	("kp.", 99),
	("application", 101),
	("app", 101),
];

const MODIFIERS: &[(u8, &str, &str)] = &[
	(0x01, "ctrl", "lctrl"),
	(0x02, "shift", "lshift"),
	(0x04, "alt", "lalt"),
	(0x08, "win", "lwin"),
	(0x10, "rctrl", "rctrl"),
	(0x20, "rshift", "rshift"),
	(0x40, "ralt", "ralt"),
	(0x80, "rwin", "rwin"),
];

const MODIFIER_ALIASES: &[(&str, u8)] = &[
	("control", 0x01),
	("lcontrol", 0x01),
	("gui", 0x08),
	("lgui", 0x08),
	("super", 0x08),
	("lsuper", 0x08),
	("meta", 0x08),
	("cmd", 0x08),
	("rcontrol", 0x10),
	("altgr", 0x40),
	("rgui", 0x80),
	("rsuper", 0x80),
	("rmeta", 0x80),
];

pub fn key_usage(name: &str) -> Option<u8> {
	let lower = name.trim().to_ascii_lowercase();
	let n = lower.as_str();
	if n.is_empty() {
		return None;
	}
	if let Some(hex) = n.strip_prefix("0x") {
		return u8::from_str_radix(hex, 16).ok();
	}
	let b = n.as_bytes();
	if b.len() == 1 {
		let c = b[0];
		if c.is_ascii_lowercase() {
			return Some(4 + (c - b'a'));
		}
		if (b'1'..=b'9').contains(&c) {
			return Some(30 + (c - b'1'));
		}
		if c == b'0' {
			return Some(39);
		}
	}
	if let Some(num) = n.strip_prefix('f').and_then(|f| f.parse::<u8>().ok()) {
		return match num {
			1..=12 => Some(57 + num),
			13..=24 => Some(104 + num - 13),
			_ => None,
		};
	}
	if let Some(d) = n
		.strip_prefix("kp")
		.filter(|k| k.len() == 1)
		.and_then(|k| k.chars().next())
		.and_then(|c| c.to_digit(10))
	{
		return Some(if d == 0 { 98 } else { 88 + d as u8 });
	}
	if let Some((code, _)) = NAMED_KEYS.iter().find(|(_, nm)| *nm == n) {
		return Some(*code);
	}
	KEY_ALIASES
		.iter()
		.find(|(nm, _)| *nm == n)
		.map(|(_, code)| *code)
}

pub fn key_name(usage: u8) -> String {
	match usage {
		4..=29 => ((b'a' + usage - 4) as char).to_string(),
		30..=38 => ((b'1' + usage - 30) as char).to_string(),
		39 => "0".to_string(),
		58..=69 => format!("f{}", usage - 57),
		89..=97 => format!("kp{}", usage - 88),
		98 => "kp0".to_string(),
		104..=115 => format!("f{}", usage - 104 + 13),
		_ => NAMED_KEYS
			.iter()
			.find(|(c, _)| *c == usage)
			.map(|(_, n)| n.to_string())
			.unwrap_or_else(|| format!("0x{usage:02x}")),
	}
}

pub fn modifier_bit(name: &str) -> Option<u8> {
	let n = name.trim().to_ascii_lowercase();
	MODIFIERS
		.iter()
		.find(|(_, s, l)| *s == n || *l == n)
		.map(|(b, _, _)| *b)
		.or_else(|| {
			MODIFIER_ALIASES
				.iter()
				.find(|(a, _)| *a == n)
				.map(|(_, b)| *b)
		})
}

pub fn modifier_short(bit: u8) -> Option<&'static str> {
	MODIFIERS
		.iter()
		.find(|(b, _, _)| *b == bit)
		.map(|(_, s, _)| *s)
}

pub fn modifier_long(bit: u8) -> Option<&'static str> {
	MODIFIERS
		.iter()
		.find(|(b, _, _)| *b == bit)
		.map(|(_, _, l)| *l)
}

pub fn modifier_bits() -> impl Iterator<Item = u8> {
	MODIFIERS.iter().map(|(b, _, _)| *b)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn letters_digits_function_keys() {
		assert_eq!(key_usage("a"), Some(4));
		assert_eq!(key_usage("Z"), Some(29));
		assert_eq!(key_usage("1"), Some(30));
		assert_eq!(key_usage("0"), Some(39));
		assert_eq!(key_usage("f1"), Some(58));
		assert_eq!(key_usage("F12"), Some(69));
		assert_eq!(key_usage("f13"), Some(104));
		assert_eq!(key_usage("f24"), Some(115));
		assert_eq!(key_usage("f25"), None);
		assert_eq!(key_usage("kp1"), Some(89));
		assert_eq!(key_usage("kp0"), Some(98));
		assert_eq!(key_usage("0x68"), Some(0x68));
		assert_eq!(key_usage("-"), Some(45));
		assert_eq!(key_usage("lctrl"), None);
		assert_eq!(key_usage(""), None);
	}

	#[test]
	fn names_round_trip() {
		for u in 0..=255u8 {
			assert_eq!(key_usage(&key_name(u)), Some(u), "usage {u}");
		}
		assert_eq!(key_name(44), "space");
		assert_eq!(key_name(0xe0), "0xe0");
	}

	#[test]
	fn modifiers() {
		assert_eq!(modifier_bit("ctrl"), Some(1));
		assert_eq!(modifier_bit("LCtrl"), Some(1));
		assert_eq!(modifier_bit("win"), Some(8));
		assert_eq!(modifier_bit("super"), Some(8));
		assert_eq!(modifier_bit("rgui"), Some(0x80));
		assert_eq!(modifier_bit("a"), None);
		for b in modifier_bits() {
			assert_eq!(modifier_bit(modifier_short(b).unwrap()), Some(b));
			assert_eq!(modifier_bit(modifier_long(b).unwrap()), Some(b));
		}
	}
}
