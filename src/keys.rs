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

#[cfg(feature = "gui")]
const EVDEV_USAGES: &[(u16, u8)] = &[
	(1, 41),
	(2, 30),
	(3, 31),
	(4, 32),
	(5, 33),
	(6, 34),
	(7, 35),
	(8, 36),
	(9, 37),
	(10, 38),
	(11, 39),
	(12, 45),
	(13, 46),
	(14, 42),
	(15, 43),
	(16, 20),
	(17, 26),
	(18, 8),
	(19, 21),
	(20, 23),
	(21, 28),
	(22, 24),
	(23, 12),
	(24, 18),
	(25, 19),
	(26, 47),
	(27, 48),
	(28, 40),
	(29, 0xE0),
	(30, 4),
	(31, 22),
	(32, 7),
	(33, 9),
	(34, 10),
	(35, 11),
	(36, 13),
	(37, 14),
	(38, 15),
	(39, 51),
	(40, 52),
	(41, 53),
	(42, 0xE1),
	(43, 49),
	(44, 29),
	(45, 27),
	(46, 6),
	(47, 25),
	(48, 5),
	(49, 17),
	(50, 16),
	(51, 54),
	(52, 55),
	(53, 56),
	(54, 0xE5),
	(55, 85),
	(56, 0xE2),
	(57, 44),
	(58, 57),
	(59, 58),
	(60, 59),
	(61, 60),
	(62, 61),
	(63, 62),
	(64, 63),
	(65, 64),
	(66, 65),
	(67, 66),
	(68, 67),
	(69, 83),
	(70, 71),
	(71, 95),
	(72, 96),
	(73, 97),
	(74, 86),
	(75, 92),
	(76, 93),
	(77, 94),
	(78, 87),
	(79, 89),
	(80, 90),
	(81, 91),
	(82, 98),
	(83, 99),
	(86, 100),
	(87, 68),
	(88, 69),
	(96, 88),
	(97, 0xE4),
	(98, 84),
	(99, 70),
	(100, 0xE6),
	(102, 74),
	(103, 82),
	(104, 75),
	(105, 80),
	(106, 79),
	(107, 77),
	(108, 81),
	(109, 78),
	(110, 73),
	(111, 76),
	(119, 72),
	(125, 0xE3),
	(126, 0xE7),
	(127, 101),
	(183, 104),
	(184, 105),
	(185, 106),
	(186, 107),
	(187, 108),
	(188, 109),
	(189, 110),
	(190, 111),
	(191, 112),
	(192, 113),
	(193, 114),
	(194, 115),
];

#[cfg(feature = "gui")]
const GDK_NAMES: &[(&str, u8)] = &[
	("bracketleft", 47),
	("bracketright", 48),
	("apostrophe", 52),
	("caps_lock", 57),
	("scroll_lock", 71),
	("prior", 75),
	("page_up", 75),
	("next", 78),
	("page_down", 78),
	("num_lock", 83),
	("kp_divide", 84),
	("kp_multiply", 85),
	("kp_subtract", 86),
	("kp_add", 87),
	("kp_enter", 88),
	("kp_decimal", 99),
	("iso_left_tab", 43),
	("control_l", 0xE0),
	("shift_l", 0xE1),
	("alt_l", 0xE2),
	("super_l", 0xE3),
	("meta_l", 0xE3),
	("control_r", 0xE4),
	("shift_r", 0xE5),
	("alt_r", 0xE6),
	("iso_level3_shift", 0xE6),
	("super_r", 0xE7),
	("meta_r", 0xE7),
];

#[cfg(feature = "gui")]
pub fn usage_from_evdev(code: u32) -> Option<u8> {
	EVDEV_USAGES
		.iter()
		.find(|(c, _)| u32::from(*c) == code)
		.map(|(_, u)| *u)
}

#[cfg(feature = "gui")]
pub fn usage_from_gdk_name(name: &str) -> Option<u8> {
	let n = name.trim().to_ascii_lowercase();
	if let Some((_, u)) = GDK_NAMES.iter().find(|(g, _)| *g == n) {
		return Some(*u);
	}
	if let Some(d) = n.strip_prefix("kp_").filter(|d| d.len() == 1) {
		return key_usage(&format!("kp{d}"));
	}
	if n.starts_with("0x") {
		return None;
	}
	key_usage(&n)
}

#[cfg(feature = "gui")]
pub fn modifier_usage_bit(usage: u8) -> Option<u8> {
	(0xE0..=0xE7)
		.contains(&usage)
		.then(|| 1u8 << (usage - 0xE0))
}

#[cfg(feature = "gui")]
const KEY_LABELS: &[(u8, &str)] = &[
	(40, "Enter"),
	(41, "Esc"),
	(42, "Backspace"),
	(43, "Tab"),
	(44, "Space"),
	(45, "-"),
	(46, "="),
	(47, "["),
	(48, "]"),
	(49, "\\"),
	(50, "#"),
	(51, ";"),
	(52, "'"),
	(53, "`"),
	(54, ","),
	(55, "."),
	(56, "/"),
	(57, "Caps Lock"),
	(70, "Print Screen"),
	(71, "Scroll Lock"),
	(72, "Pause"),
	(73, "Insert"),
	(74, "Home"),
	(75, "Page Up"),
	(76, "Delete"),
	(77, "End"),
	(78, "Page Down"),
	(79, "Right"),
	(80, "Left"),
	(81, "Down"),
	(82, "Up"),
	(83, "Num Lock"),
	(84, "Keypad /"),
	(85, "Keypad *"),
	(86, "Keypad -"),
	(87, "Keypad +"),
	(88, "Keypad Enter"),
	(99, "Keypad ."),
	(100, "\\"),
	(101, "Menu"),
];

#[cfg(feature = "gui")]
pub fn key_label(usage: u8) -> String {
	match usage {
		4..=29 => ((b'A' + usage - 4) as char).to_string(),
		30..=38 => ((b'1' + usage - 30) as char).to_string(),
		39 => "0".to_string(),
		58..=69 => format!("F{}", usage - 57),
		89..=97 => format!("Keypad {}", usage - 88),
		98 => "Keypad 0".to_string(),
		104..=115 => format!("F{}", usage - 104 + 13),
		_ => KEY_LABELS
			.iter()
			.find(|(c, _)| *c == usage)
			.map(|(_, n)| n.to_string())
			.unwrap_or_else(|| format!("Key 0x{usage:02X}")),
	}
}

#[cfg(feature = "gui")]
pub fn modifier_label(bit: u8) -> Option<&'static str> {
	Some(match bit {
		0x01 => "Ctrl",
		0x02 => "Shift",
		0x04 => "Alt",
		0x08 => "Super",
		0x10 => "Right Ctrl",
		0x20 => "Right Shift",
		0x40 => "Right Alt",
		0x80 => "Right Super",
		_ => return None,
	})
}

#[cfg(feature = "gui")]
pub fn shortcut_label(mods: u8, usage: u8) -> String {
	let mut parts: Vec<String> = modifier_bits()
		.filter(|b| mods & b != 0)
		.filter_map(modifier_label)
		.map(str::to_string)
		.collect();
	if usage != 0 || parts.is_empty() {
		parts.push(key_label(usage));
	}
	parts.join("+")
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

	#[cfg(feature = "gui")]
	#[test]
	fn gdk_and_evdev_mapping() {
		assert_eq!(usage_from_evdev(30), Some(4));
		assert_eq!(usage_from_evdev(2), Some(30));
		assert_eq!(usage_from_evdev(29), Some(0xE0));
		assert_eq!(usage_from_evdev(126), Some(0xE7));
		assert_eq!(usage_from_evdev(194), Some(115));
		assert_eq!(usage_from_evdev(0), None);
		assert_eq!(usage_from_gdk_name("A"), Some(4));
		assert_eq!(usage_from_gdk_name("Return"), Some(40));
		assert_eq!(usage_from_gdk_name("Escape"), Some(41));
		assert_eq!(usage_from_gdk_name("BackSpace"), Some(42));
		assert_eq!(usage_from_gdk_name("F13"), Some(104));
		assert_eq!(usage_from_gdk_name("KP_7"), Some(95));
		assert_eq!(usage_from_gdk_name("Page_Up"), Some(75));
		assert_eq!(usage_from_gdk_name("Control_R"), Some(0xE4));
		assert_eq!(usage_from_gdk_name("exclam"), None);
		assert_eq!(modifier_usage_bit(0xE0), Some(1));
		assert_eq!(modifier_usage_bit(0xE7), Some(0x80));
		assert_eq!(modifier_usage_bit(4), None);
		for (_, u) in EVDEV_USAGES {
			if modifier_usage_bit(*u).is_none() {
				assert_eq!(key_usage(&key_name(*u)), Some(*u));
			}
		}
	}

	#[cfg(feature = "gui")]
	#[test]
	fn human_labels() {
		assert_eq!(shortcut_label(0x01, 6), "Ctrl+C");
		assert_eq!(shortcut_label(0x01 | 0x02, 4), "Ctrl+Shift+A");
		assert_eq!(shortcut_label(0x04, 0), "Alt");
		assert_eq!(shortcut_label(0x80, 104), "Right Super+F13");
		assert_eq!(shortcut_label(0, 44), "Space");
		assert_eq!(shortcut_label(0, 98), "Keypad 0");
		assert_eq!(shortcut_label(0, 49), "\\");
		assert_eq!(shortcut_label(0, 0xE0), "Key 0xE0");
		for b in modifier_bits() {
			assert!(modifier_label(b).is_some());
		}
	}
}
