use crate::models::Conn;

const CHARGING_MAX: u8 = 99;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
	Charging,
	Full,
	Discharging,
}

pub fn shown_percent(percent: u8, charging: bool) -> u8 {
	percent.min(if charging { CHARGING_MAX } else { 100 })
}

pub fn status(percent: u8, charging: bool, conn: Option<Conn>) -> Status {
	if charging {
		Status::Charging
	} else if percent >= 100 && conn.is_some_and(|c| c.is_wired()) {
		Status::Full
	} else {
		Status::Discharging
	}
}

pub fn describe(percent: u8, charging: bool, conn: Option<Conn>) -> String {
	let suffix = match status(percent, charging, conn) {
		Status::Charging => " (charging)",
		Status::Full => " (full)",
		Status::Discharging => "",
	};
	format!("{percent}%{suffix}")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn charging_never_shows_one_hundred() {
		assert_eq!(shown_percent(100, true), 99);
		assert_eq!(shown_percent(99, true), 99);
		assert_eq!(shown_percent(55, true), 55);
		assert_eq!(shown_percent(100, false), 100);
	}

	#[test]
	fn full_needs_the_cable_and_a_finished_charge() {
		assert_eq!(status(100, false, Some(Conn::Wired)), Status::Full);
		assert_eq!(status(99, true, Some(Conn::Wired)), Status::Charging);
		assert_eq!(status(99, false, Some(Conn::Wired)), Status::Discharging);
		assert_eq!(
			status(100, false, Some(Conn::Dongle8k)),
			Status::Discharging
		);
		assert_eq!(status(100, false, None), Status::Discharging);
	}

	#[test]
	fn descriptions() {
		assert_eq!(describe(99, true, Some(Conn::Wired)), "99% (charging)");
		assert_eq!(describe(100, false, Some(Conn::Wired)), "100% (full)");
		assert_eq!(describe(100, false, Some(Conn::Dongle8k)), "100%");
	}
}
