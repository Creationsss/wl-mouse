use anyhow::{bail, Result};

use super::action::{Action, DPI_CYCLE};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
	Left,
	Right,
	Middle,
	Back,
	Forward,
	Dpi,
	DongleTop,
	DongleMiddle,
	DongleBottom,
}

pub const MOUSE_BUTTONS: [Btn; 5] = [Btn::Left, Btn::Right, Btn::Middle, Btn::Back, Btn::Forward];
pub const DONGLE_BUTTONS: [Btn; 3] = [Btn::DongleTop, Btn::DongleMiddle, Btn::DongleBottom];

impl Btn {
	pub fn index(self) -> u8 {
		match self {
			Btn::Left => 1,
			Btn::Right => 2,
			Btn::Middle => 3,
			Btn::Back => 4,
			Btn::Forward => 5,
			Btn::Dpi => 20,
			Btn::DongleBottom => 48,
			Btn::DongleMiddle => 49,
			Btn::DongleTop => 50,
		}
	}

	pub fn name(self) -> &'static str {
		match self {
			Btn::Left => "left",
			Btn::Right => "right",
			Btn::Middle => "middle",
			Btn::Back => "back",
			Btn::Forward => "forward",
			Btn::Dpi => "dpi",
			Btn::DongleTop => "dongle-top",
			Btn::DongleMiddle => "dongle-middle",
			Btn::DongleBottom => "dongle-bottom",
		}
	}

	pub fn is_dongle(self) -> bool {
		DONGLE_BUTTONS.contains(&self)
	}

	pub fn default_action(self) -> Action {
		match self {
			Btn::Left => Action::Button(1),
			Btn::Right => Action::Button(2),
			Btn::Middle => Action::Button(3),
			Btn::Back => Action::Button(4),
			Btn::Forward => Action::Button(5),
			Btn::Dpi => Action::Dpi(DPI_CYCLE),
			Btn::DongleBottom => Action::PollingCycle,
			Btn::DongleMiddle => Action::Dpi(DPI_CYCLE),
			Btn::DongleTop => Action::LodCycle,
		}
	}

	pub fn parse(s: &str) -> Result<Self> {
		Ok(match s.trim().to_ascii_lowercase().as_str() {
			"left" | "l" => Btn::Left,
			"right" | "r" => Btn::Right,
			"middle" | "m" | "wheel" => Btn::Middle,
			"back" | "backward" | "side-back" | "mouse4" => Btn::Back,
			"forward" | "fwd" | "side-forward" | "mouse5" => Btn::Forward,
			"dpi" => Btn::Dpi,
			"dongle-top" | "dongle-lod" => Btn::DongleTop,
			"dongle-middle" | "dongle-dpi" => Btn::DongleMiddle,
			"dongle-bottom" | "dongle-polling" | "dongle-polling-rate" => Btn::DongleBottom,
			other => bail!(
				"unknown button '{other}' (left, right, middle, back, forward, dongle-top, dongle-middle, dongle-bottom)"
			),
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn buttons_and_defaults() {
		let idx: Vec<u8> = [
			Btn::Left,
			Btn::Right,
			Btn::Middle,
			Btn::Back,
			Btn::Forward,
			Btn::Dpi,
			Btn::DongleBottom,
			Btn::DongleMiddle,
			Btn::DongleTop,
		]
		.iter()
		.map(|b| b.index())
		.collect();
		assert_eq!(idx, vec![1, 2, 3, 4, 5, 20, 48, 49, 50]);
		for b in MOUSE_BUTTONS {
			assert_eq!(b.default_action(), Action::Button(b.index()));
			assert_eq!(Btn::parse(b.name()).unwrap(), b);
		}
		for b in DONGLE_BUTTONS {
			assert_eq!(Btn::parse(b.name()).unwrap(), b);
		}
		assert!(Btn::parse("thumb").is_err());
	}
}
