use super::action::{Action, MacroMode, DPI_CYCLE, DPI_CYCLE_DOWN, DPI_DOWN, DPI_UP};
use super::btn::Btn;
use crate::keys;

const NNBSP: char = '\u{202F}';

const BUTTON_LABELS: &[(u8, &str)] = &[
	(1, "Left Click"),
	(2, "Right Click"),
	(3, "Middle Click"),
	(4, "Back"),
	(5, "Forward"),
	(6, "Button 6"),
	(7, "Button 7"),
	(8, "Button 8"),
	(16, "Scroll Up"),
	(17, "Scroll Down"),
];

const MEDIA_LABELS: &[(u16, &str)] = &[
	(0xCD, "Play/Pause"),
	(0xB5, "Next Track"),
	(0xB6, "Previous Track"),
	(0xB7, "Stop"),
	(0xB8, "Eject"),
	(0xE2, "Mute"),
	(0xE9, "Volume Up"),
	(0xEA, "Volume Down"),
	(0x183, "Media Player"),
	(0x18A, "Mail"),
	(0x192, "Calculator"),
	(0x194, "My Computer"),
	(0x196, "Web Browser"),
	(0x223, "Browser Home"),
	(0x227, "Browser Refresh"),
	(0x6F, "Brightness Up"),
	(0x70, "Brightness Down"),
	(0x21B, "Copy"),
	(0x21C, "Cut"),
	(0x21D, "Paste"),
];

pub(crate) fn btn_label(b: Btn) -> &'static str {
	match b {
		Btn::Left => "Left Button",
		Btn::Right => "Right Button",
		Btn::Middle => "Middle Button",
		Btn::Back => "Back Button",
		Btn::Forward => "Forward Button",
		Btn::Dpi => "DPI Button",
		Btn::DongleTop => "Top Dongle Button",
		Btn::DongleMiddle => "Middle Dongle Button",
		Btn::DongleBottom => "Bottom Dongle Button",
	}
}

pub(crate) fn button_label(code: u8) -> String {
	BUTTON_LABELS
		.iter()
		.find(|(c, _)| *c == code)
		.map(|(_, n)| n.to_string())
		.unwrap_or_else(|| format!("Button {code}"))
}

pub(crate) fn media_label(usage: u16) -> String {
	MEDIA_LABELS
		.iter()
		.find(|(c, _)| *c == usage)
		.map(|(_, n)| n.to_string())
		.unwrap_or_else(|| format!("Media Key 0x{usage:04X}"))
}

pub(crate) fn dpi_label(code: u8) -> &'static str {
	match code {
		DPI_UP => "DPI Up",
		DPI_DOWN => "DPI Down",
		DPI_CYCLE => "Cycle DPI Up",
		DPI_CYCLE_DOWN => "Cycle DPI Down",
		_ => "DPI Action",
	}
}

pub(crate) fn profile_label(code: u8) -> &'static str {
	match code {
		1 => "Profile Up",
		2 => "Profile Down",
		3 => "Cycle Profiles Up",
		4 => "Cycle Profiles Down",
		_ => "Profile Action",
	}
}

pub(crate) fn describe(a: &Action) -> String {
	match a {
		Action::Disable => "Disabled".to_string(),
		Action::Button(c) => button_label(*c),
		Action::DoubleClick => "Double Click".to_string(),
		Action::Key { mods, usage } => keys::shortcut_label(*mods, *usage),
		Action::Media(u) => media_label(*u),
		Action::Dpi(c) => dpi_label(*c).to_string(),
		Action::DpiLock(x, y) if x == y => format!("DPI Lock · {x}{NNBSP}DPI"),
		Action::DpiLock(x, y) => format!("DPI Lock · {x} × {y}{NNBSP}DPI"),
		Action::Profile(c) => profile_label(*c).to_string(),
		Action::PollingCycle => "Cycle Polling Rate".to_string(),
		Action::LodCycle => "Cycle Lift-Off Distance".to_string(),
		Action::Macro { id, mode } => match mode {
			MacroMode::Times(1) => format!("Macro {id}"),
			MacroMode::Times(n) => format!("Macro {id} · Run {n} Times"),
			MacroMode::Hold => format!("Macro {id} · Repeat While Held"),
			MacroMode::Toggle => format!("Macro {id} · Toggle Repeat"),
		},
		Action::Raw { .. } => format!("Custom Action · {a}"),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn d(s: &str) -> String {
		describe(&Action::parse(s).unwrap())
	}

	#[test]
	fn human_descriptions() {
		assert_eq!(d("left"), "Left Click");
		assert_eq!(d("scroll-down"), "Scroll Down");
		assert_eq!(d("button7"), "Button 7");
		assert_eq!(d("key:ctrl+c"), "Ctrl+C");
		assert_eq!(d("key:ctrl+shift+a"), "Ctrl+Shift+A");
		assert_eq!(d("key:alt"), "Alt");
		assert_eq!(d("media:play-pause"), "Play/Pause");
		assert_eq!(d("media:0x1234"), "Media Key 0x1234");
		assert_eq!(d("dpi-up"), "DPI Up");
		assert_eq!(d("dpi-cycle-down"), "Cycle DPI Down");
		assert_eq!(d("dpi-lock:800"), "DPI Lock · 800\u{202F}DPI");
		assert_eq!(d("dpi-lock:800x1600"), "DPI Lock · 800 × 1600\u{202F}DPI");
		assert_eq!(d("profile-cycle"), "Cycle Profiles Up");
		assert_eq!(d("polling-cycle"), "Cycle Polling Rate");
		assert_eq!(d("lod-cycle"), "Cycle Lift-Off Distance");
		assert_eq!(d("macro:2"), "Macro 2");
		assert_eq!(d("macro:3:times=7"), "Macro 3 · Run 7 Times");
		assert_eq!(d("macro:4:hold"), "Macro 4 · Repeat While Held");
		assert_eq!(d("macro:1:toggle"), "Macro 1 · Toggle Repeat");
		assert_eq!(d("double-click"), "Double Click");
		assert_eq!(d("disable"), "Disabled");
		assert_eq!(d("raw:20:0102"), "Custom Action · raw:20:0102");
	}

	#[test]
	fn every_known_code_has_a_label() {
		for (c, _) in super::super::action::BUTTON_CODES {
			assert!(!button_label(*c).starts_with("Button ") || (6..=8).contains(c));
		}
		for (u, _) in super::super::action::MEDIA {
			assert!(!media_label(*u).starts_with("Media Key"));
		}
		assert_eq!(MEDIA_LABELS.len(), super::super::action::MEDIA.len());
		assert_eq!(btn_label(Btn::Back), "Back Button");
	}
}
