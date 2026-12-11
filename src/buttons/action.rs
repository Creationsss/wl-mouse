use super::packets::DOUBLE_CLICK;

pub(super) const DPI_UP: u8 = 1;
pub(super) const DPI_DOWN: u8 = 2;
const DPI_LOCK: u8 = 5;
pub(super) const DPI_CYCLE: u8 = 6;
pub(super) const DPI_CYCLE_DOWN: u8 = 7;

pub(super) const BUTTON_CODES: &[(u8, &str)] = &[
	(1, "left"),
	(2, "right"),
	(3, "middle"),
	(4, "back"),
	(5, "forward"),
	(6, "button6"),
	(7, "button7"),
	(8, "button8"),
	(16, "scroll-up"),
	(17, "scroll-down"),
];

pub(super) const MEDIA: &[(u16, &str)] = &[
	(0xCD, "play-pause"),
	(0xB5, "next"),
	(0xB6, "prev"),
	(0xB7, "stop"),
	(0xB8, "eject"),
	(0xE2, "mute"),
	(0xE9, "volume-up"),
	(0xEA, "volume-down"),
	(0x183, "media-player"),
	(0x18A, "mail"),
	(0x192, "calculator"),
	(0x194, "my-computer"),
	(0x196, "browser"),
	(0x223, "www-home"),
	(0x227, "www-refresh"),
	(0x6F, "lighting-up"),
	(0x70, "lighting-down"),
	(0x21B, "copy"),
	(0x21C, "cut"),
	(0x21D, "paste"),
];

pub(super) const MEDIA_ALIASES: &[(&str, u16)] = &[
	("playpause", 0xCD),
	("play", 0xCD),
	("next-track", 0xB5),
	("previous", 0xB6),
	("prev-track", 0xB6),
	("previous-track", 0xB6),
	("vol+", 0xE9),
	("vol-", 0xEA),
	("volume+", 0xE9),
	("volume-", 0xEA),
	("vol-up", 0xE9),
	("vol-down", 0xEA),
	("media-select", 0x183),
	("player", 0x183),
	("email", 0x18A),
	("calc", 0x192),
	("mypc", 0x194),
	("my-pc", 0x194),
	("explorer", 0x196),
	("home", 0x223),
	("refresh", 0x227),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MacroMode {
	Times(u8),
	Hold,
	Toggle,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
	Disable,
	Button(u8),
	DoubleClick,
	Key { mods: u8, usage: u8 },
	Media(u16),
	Dpi(u8),
	DpiLock(u16, u16),
	Profile(u8),
	PollingCycle,
	LodCycle,
	Macro { id: u16, mode: MacroMode },
	Raw { kind: u8, data: Vec<u8> },
}

impl Action {
	pub fn encode(&self) -> (u8, Vec<u8>) {
		match self {
			Action::Disable => (0, vec![]),
			Action::Button(c) => (1, vec![*c]),
			Action::DoubleClick => (2, DOUBLE_CLICK.to_vec()),
			Action::Key { mods, usage } => (4, vec![*mods, *usage]),
			Action::Media(u) => (5, u.to_be_bytes().to_vec()),
			Action::Dpi(c) => (7, vec![*c]),
			Action::DpiLock(x, y) => {
				let (x, y) = (x.to_be_bytes(), y.to_be_bytes());
				(7, vec![DPI_LOCK, x[0], x[1], y[0], y[1]])
			}
			Action::Profile(c) => (8, vec![*c]),
			Action::PollingCycle => (13, vec![3]),
			Action::LodCycle => (14, vec![3]),
			Action::Macro { id, mode } => {
				let i = id.to_be_bytes();
				match mode {
					MacroMode::Times(n) => (16, vec![i[0], i[1], *n]),
					MacroMode::Hold => (17, vec![i[0], i[1]]),
					MacroMode::Toggle => (18, vec![i[0], i[1]]),
				}
			}
			Action::Raw { kind, data } => (*kind, data.clone()),
		}
	}

	pub fn decode(kind: u8, data: &[u8]) -> Action {
		let raw = || Action::Raw {
			kind,
			data: data.to_vec(),
		};
		match kind {
			0 if data.is_empty() => Action::Disable,
			1 if data.len() == 1 && BUTTON_CODES.iter().any(|(c, _)| *c == data[0]) => {
				Action::Button(data[0])
			}
			2 if data == DOUBLE_CLICK => Action::DoubleClick,
			4 if data.len() == 2 => Action::Key {
				mods: data[0],
				usage: data[1],
			},
			5 if data.len() == 2 => Action::Media(u16::from_be_bytes([data[0], data[1]])),
			7 if data.len() == 1 && matches!(data[0], 1 | 2 | 6 | 7) => Action::Dpi(data[0]),
			7 if data.len() == 5 && data[0] == DPI_LOCK => Action::DpiLock(
				u16::from_be_bytes([data[1], data[2]]),
				u16::from_be_bytes([data[3], data[4]]),
			),
			8 if data.len() == 1 && (1..=4).contains(&data[0]) => Action::Profile(data[0]),
			13 if data == [3] => Action::PollingCycle,
			14 if data == [3] => Action::LodCycle,
			16..=18 => {
				let need = if kind == 16 { 3 } else { 2 };
				if data.len() != need {
					return raw();
				}
				let id = u16::from_be_bytes([data[0], data[1]]);
				if !(1..=4).contains(&id) {
					return raw();
				}
				let mode = match kind {
					16 => MacroMode::Times(data[2]),
					17 => MacroMode::Hold,
					_ => MacroMode::Toggle,
				};
				Action::Macro { id, mode }
			}
			_ => raw(),
		}
	}

	pub fn type_name(&self) -> &'static str {
		match self {
			Action::Disable => "disabled",
			Action::Button(_) => "button",
			Action::DoubleClick => "double_click",
			Action::Key { .. } => "keyboard",
			Action::Media(_) => "media",
			Action::Dpi(_) | Action::DpiLock(..) => "dpi",
			Action::Profile(_) => "profile",
			Action::PollingCycle => "polling_rate",
			Action::LodCycle => "lod",
			Action::Macro { .. } => "macro",
			Action::Raw { .. } => "raw",
		}
	}

	pub fn macro_id(&self) -> Option<u16> {
		match self {
			Action::Macro { id, .. } => Some(*id),
			_ => None,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn encodings_match_hub_menu() {
		let cases: &[(&str, u8, &[u8])] = &[
			("disable", 0, &[]),
			("left", 1, &[1]),
			("forward", 1, &[5]),
			("scroll-up", 1, &[16]),
			("scroll-down", 1, &[17]),
			("double-click", 2, &[1, 1, 2, 0, 100]),
			("key:ctrl+shift+a", 4, &[3, 4]),
			("key:rwin+f13", 4, &[0x80, 104]),
			("key:alt", 4, &[4, 0]),
			("media:play-pause", 5, &[0x00, 0xCD]),
			("media:media-player", 5, &[0x01, 0x83]),
			("media:www-refresh", 5, &[0x02, 0x27]),
			("dpi-up", 7, &[1]),
			("dpi-down", 7, &[2]),
			("dpi-cycle", 7, &[6]),
			("dpi-cycle-down", 7, &[7]),
			("dpi-lock:800", 7, &[5, 0x03, 0x20, 0x03, 0x20]),
			("dpi-lock:800x1600", 7, &[5, 0x03, 0x20, 0x06, 0x40]),
			("profile-cycle", 8, &[3]),
			("profile-cycle-down", 8, &[4]),
			("polling-cycle", 13, &[3]),
			("lod-cycle", 14, &[3]),
			("macro:2", 16, &[0, 2, 1]),
			("macro:3:times=7", 16, &[0, 3, 7]),
			("macro:4:hold", 17, &[0, 4]),
			("macro:1:toggle", 18, &[0, 1]),
			("raw:20:0102", 20, &[1, 2]),
			("raw:9", 9, &[]),
		];
		for (s, kind, data) in cases {
			let a = Action::parse(s).unwrap();
			assert_eq!(a.encode(), (*kind, data.to_vec()), "{s}");
			let back = Action::decode(*kind, data);
			assert_eq!(back, a, "{s}");
			assert_eq!(back.to_string(), *s, "{s}");
			assert_eq!(Action::parse(&back.to_string()).unwrap(), a);
		}
	}

	#[test]
	fn unknown_payloads_decode_to_raw() {
		assert_eq!(
			Action::decode(1, &[9]),
			Action::Raw {
				kind: 1,
				data: vec![9]
			}
		);
		assert_eq!(Action::decode(16, &[0, 9, 1]).type_name(), "raw");
		assert_eq!(Action::decode(2, &[1, 2, 2, 0, 100]).type_name(), "raw");
		assert_eq!(Action::decode(0xFF, &[]).to_string(), "raw:255");
	}
}
