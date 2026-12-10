use super::*;

pub fn at(resp: &Buf, hid_index: u8, k: usize) -> u8 {
	resp[k - hid_index as usize]
}

pub fn at_u16(resp: &Buf, hid_index: u8, k: usize) -> u16 {
	((at(resp, hid_index, k) as u16) << 8) | at(resp, hid_index, k + 1) as u16
}

pub fn base(device_id: u8, len: u8, page: u8, cmd: u8) -> Buf {
	let mut buf = [0u8; REPORT_SIZE];
	buf[2] = device_id;
	buf[3] = len;
	buf[4] = page;
	buf[5] = cmd;
	buf
}

fn build_profile_get(len: u8, page: u8, cmd: u8, profile: u8) -> Buf {
	let mut buf = base(0x02, len, page, cmd);
	buf[6] = profile;
	buf
}

fn build_profile_set(len: u8, page: u8, cmd: u8, profile: u8, value: u8) -> Buf {
	let mut buf = build_profile_get(len, page, cmd, profile);
	buf[7] = value;
	buf
}

pub fn resp_u8(resp: &Buf, hid_index: u8) -> u8 {
	at(resp, hid_index, 8)
}

pub fn resp_bool(resp: &Buf, hid_index: u8) -> bool {
	resp_u8(resp, hid_index) == 1
}

pub fn build_get_firmware(device_id: u8) -> Buf {
	base(device_id, 0x10, 0x00, 0x81)
}

pub fn parse_firmware(resp: &Buf, hid_index: u8) -> String {
	format!(
		"{}.{}.{}.{}",
		at(resp, hid_index, 7),
		at(resp, hid_index, 8),
		at(resp, hid_index, 9),
		at(resp, hid_index, 10)
	)
}

pub fn build_get_battery() -> Buf {
	base(0x02, 0x02, 0x00, 0x83)
}

pub fn parse_battery(resp: &Buf, hid_index: u8) -> Option<(u8, bool)> {
	let charging = at(resp, hid_index, 7) == 1;
	let pct = at(resp, hid_index, 8);
	if pct == 0 || pct > 100 {
		return None;
	}
	Some((crate::battery::shown_percent(pct, charging), charging))
}

pub fn polling_code(rate: u16) -> Option<u8> {
	Some(match rate {
		125 => 8,
		250 => 4,
		500 => 2,
		1000 => 1,
		2000 => 32,
		4000 => 64,
		8000 => 128,
		_ => return None,
	})
}

pub fn polling_from_code(code: u8) -> Option<u16> {
	Some(match code {
		8 => 125,
		4 => 250,
		2 => 500,
		1 | 16 => 1000,
		32 => 2000,
		64 => 4000,
		128 => 8000,
		_ => return None,
	})
}

pub fn build_get_polling_rate(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x80, profile)
}

pub fn parse_polling_rate(resp: &Buf, hid_index: u8) -> Option<u16> {
	polling_from_code(resp_u8(resp, hid_index))
}

pub fn build_set_polling_rate(profile: u8, rate: u16) -> Option<Buf> {
	polling_code(rate).map(|raw| build_profile_set(0x02, 0x01, 0x00, profile, raw))
}

pub fn build_get_active_dpi(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x82, profile)
}

pub fn build_get_dpi_stages(profile: u8, max: u8) -> Buf {
	build_profile_set(0x0A, 0x01, 0x81, profile, max)
}

pub const MAX_STAGE_SLOTS: usize = (REPORT_SIZE - 9) / 4;

pub fn parse_dpi_stages(resp: &Buf, hid_index: u8) -> Vec<(u16, u16)> {
	let count = (at(resp, hid_index, 8) as usize).min(MAX_STAGE_SLOTS);
	(0..count)
		.map(|i| {
			let k = 9 + i * 4;
			(at_u16(resp, hid_index, k), at_u16(resp, hid_index, k + 2))
		})
		.collect()
}

pub fn build_set_dpi_stages(profile: u8, stages: &[(u16, u16)]) -> Buf {
	let mut buf = build_profile_get(0x1A, 0x01, 0x01, profile);
	let n = stages.len().min(MAX_STAGE_SLOTS);
	buf[7] = n as u8;
	for (i, (x, y)) in stages.iter().take(n).enumerate() {
		let off = 8 + i * 4;
		buf[off..off + 2].copy_from_slice(&x.to_be_bytes());
		buf[off + 2..off + 4].copy_from_slice(&y.to_be_bytes());
	}
	buf
}

pub fn build_set_active_dpi(profile: u8, stage: u8) -> Buf {
	build_profile_set(0x02, 0x01, 0x02, profile, stage)
}

pub fn build_get_dpi_special(profile: u8) -> Buf {
	build_profile_get(0x05, 0x01, 0x97, profile)
}

pub fn parse_dpi_special(resp: &Buf, hid_index: u8) -> Option<(u16, u16)> {
	if at(resp, hid_index, 12) == 0 {
		return None;
	}
	Some((at_u16(resp, hid_index, 8), at_u16(resp, hid_index, 10)))
}

pub const LOD_MODE_PLAIN: u8 = 0;
pub const LOD_MODE_STANDARD: u8 = 3;
pub const LOD_MODE_PRECISE: u8 = 11;

pub fn encode_lod(mm: f32) -> u8 {
	let tenths = (mm * 10.0).round() as i32;
	if tenths < 10 {
		(tenths.clamp(0, 0x7F) as u8) | 0x80
	} else if tenths < 20 && tenths % 10 != 0 {
		0x10 | (tenths - 10) as u8
	} else {
		(tenths / 10).clamp(0, 0x7F) as u8
	}
}

pub fn decode_lod(raw: u8) -> f32 {
	if raw >= 0x80 {
		(raw - 0x80) as f32 / 10.0
	} else if raw == 1 || raw == 2 {
		raw as f32
	} else {
		((raw >> 4) as f32 * 10.0 + (raw & 0x0F) as f32) / 10.0
	}
}

pub fn build_get_lod(profile: u8) -> Buf {
	build_profile_get(0x03, 0x01, 0x88, profile)
}

pub fn parse_lod(resp: &Buf, hid_index: u8) -> (f32, u8) {
	(decode_lod(at(resp, hid_index, 8)), at(resp, hid_index, 9))
}

pub fn build_set_lod(profile: u8, lod: f32, mode: u8) -> Buf {
	let mut buf = build_profile_set(0x03, 0x01, 0x08, profile, encode_lod(lod));
	buf[8] = mode;
	buf
}

pub fn build_get_debounce(profile: u8) -> Buf {
	build_profile_get(0x02, 0x00, 0x88, profile)
}

pub fn build_set_debounce(profile: u8, ms: u8) -> Buf {
	build_profile_set(0x02, 0x00, 0x08, profile, ms)
}

pub fn build_get_angle_snap(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x84, profile)
}

pub fn build_set_angle_snap(profile: u8, enabled: bool) -> Buf {
	build_profile_set(0x02, 0x01, 0x04, profile, enabled as u8)
}

pub fn build_get_motion_sync(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x89, profile)
}

pub fn build_set_motion_sync(profile: u8, enabled: bool) -> Buf {
	build_profile_set(0x02, 0x01, 0x09, profile, enabled as u8)
}

pub fn build_get_sleep_time(profile: u8) -> Buf {
	build_profile_get(0x03, 0x00, 0x87, profile)
}

pub fn parse_sleep_time(resp: &Buf, hid_index: u8) -> u16 {
	at_u16(resp, hid_index, 8)
}

pub fn build_set_sleep_time(profile: u8, seconds: u16) -> Buf {
	let mut buf = build_profile_get(0x03, 0x00, 0x07, profile);
	buf[7..9].copy_from_slice(&seconds.to_be_bytes());
	buf
}

pub fn build_get_profile_id() -> Buf {
	base(0x02, 0x01, 0x00, 0x85)
}

pub fn build_get_profile_count() -> Buf {
	base(0x02, 0x01, 0x00, 0x86)
}

pub fn build_set_profile_id(id: u8) -> Buf {
	let mut buf = base(0x02, 0x01, 0x00, 0x05);
	buf[6] = id;
	buf
}

pub fn build_get_angle_tune(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x94, profile)
}

pub fn decode_angle_tune(raw: u8) -> i8 {
	raw as i8
}

pub fn build_set_angle_tune(profile: u8, value: i8) -> Buf {
	build_profile_set(0x02, 0x01, 0x14, profile, value as u8)
}

pub fn build_get_hyper_mode(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x8B, profile)
}

pub fn build_set_hyper_mode(profile: u8, enabled: bool) -> Buf {
	build_profile_set(0x02, 0x01, 0x0B, profile, enabled as u8)
}

pub fn build_get_turbo_mode(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x93, profile)
}

pub fn build_set_turbo_mode(profile: u8, enabled: bool) -> Buf {
	build_profile_set(0x02, 0x01, 0x13, profile, enabled as u8)
}

pub fn build_get_ripple_control(profile: u8) -> Buf {
	build_profile_get(0x02, 0x01, 0x8A, profile)
}

pub fn build_set_ripple_control(profile: u8, enabled: bool) -> Buf {
	build_profile_set(0x02, 0x01, 0x0A, profile, enabled as u8)
}

pub fn build_get_sn() -> Buf {
	base(0x02, 0x14, 0x00, 0x82)
}

pub fn parse_sn(resp: &Buf, hid_index: u8) -> String {
	let start = 9 - hid_index as usize;
	let bytes: Vec<u8> = resp[start..start + 15]
		.iter()
		.copied()
		.take_while(|&b| b != 0 && b != 0xFF)
		.filter(|b| b.is_ascii_graphic() || *b == b' ')
		.collect();
	String::from_utf8_lossy(&bytes).trim().to_string()
}

pub fn build_get_paired_pid() -> Buf {
	let mut buf = base(0x01, 0x06, 0x00, 0x8B);
	buf[6] = 0x02;
	buf
}

pub fn parse_paired_pid(resp: &Buf, hid_index: u8) -> (u16, u16) {
	(at_u16(resp, hid_index, 9), at_u16(resp, hid_index, 11))
}

pub fn build_enter_bl(device_id: u8) -> Buf {
	let mut buf = base(device_id, 0x01, 0x00, 0x00);
	buf[6] = 0xB0;
	buf
}

pub fn build_factory_reset() -> Buf {
	let mut buf = base(0x02, 0x02, 0x00, 0x00);
	buf[6] = 0xC0;
	buf[7] = 0x01;
	buf
}

pub fn build_reset_dongle_defaults(device_id: u8) -> Buf {
	let mut buf = base(device_id, 0x02, 0x00, 0x00);
	buf[6] = 0xC0;
	buf[7] = 0x02;
	buf
}

pub fn build_reset_receiver() -> Buf {
	let mut buf = base(0x01, 0x00, 0x00, 0x00);
	buf[6] = 0xC0;
	buf
}
