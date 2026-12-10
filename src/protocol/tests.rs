use super::*;

fn hdr(b: &Buf) -> [u8; 6] {
	[b[2], b[3], b[4], b[5], b[6], b[7]]
}

#[test]
fn lod_packets_match_hub() {
	assert_eq!(hdr(&build_get_lod(1)), [2, 3, 1, 0x88, 1, 0]);
	let b = build_set_lod(2, 0.7, LOD_MODE_PLAIN);
	assert_eq!(
		[b[2], b[3], b[4], b[5], b[6], b[7], b[8]],
		[2, 3, 1, 8, 2, 0x87, 0]
	);
	assert_eq!(build_set_lod(1, 1.5, LOD_MODE_PRECISE)[7..9], [0x15, 11]);
	assert_eq!(build_set_lod(1, 2.0, LOD_MODE_STANDARD)[7..9], [0x02, 3]);
}

#[test]
fn lod_encoding_table() {
	let cases = [
		(0.7, 0x87),
		(0.8, 0x88),
		(0.9, 0x89),
		(1.0, 0x01),
		(1.1, 0x11),
		(1.2, 0x12),
		(1.3, 0x13),
		(1.4, 0x14),
		(1.5, 0x15),
		(1.6, 0x16),
		(1.7, 0x17),
		(1.8, 0x18),
		(1.9, 0x19),
		(2.0, 0x02),
	];
	for (mm, raw) in cases {
		assert_eq!(encode_lod(mm), raw, "encode {mm}");
		assert!((decode_lod(raw) - mm).abs() < 1e-6, "decode {raw:#x}");
	}
}

#[test]
fn polling_packets_match_hub() {
	for (hz, code) in [
		(125, 8),
		(250, 4),
		(500, 2),
		(1000, 1),
		(2000, 0x20),
		(4000, 0x40),
		(8000, 0x80),
	] {
		let b = build_set_polling_rate(3, hz).unwrap();
		assert_eq!(hdr(&b), [2, 2, 1, 0, 3, code]);
	}
	assert!(build_set_polling_rate(1, 333).is_none());
	let mut r = [0u8; 64];
	r[7] = 0x10;
	assert_eq!(parse_polling_rate(&r, 1), Some(1000));
	r[7] = 3;
	assert_eq!(parse_polling_rate(&r, 1), None);
}

#[test]
fn angle_tune_packets_match_hub() {
	for v in -30i8..=30 {
		let b = build_set_angle_tune(1, v);
		let want = if v >= 0 {
			v as u8
		} else {
			(256 + v as i16) as u8
		};
		assert_eq!(hdr(&b), [2, 2, 1, 0x14, 1, want]);
		assert_eq!(decode_angle_tune(want), v);
	}
}

#[test]
fn sleep_packets_match_hub() {
	let b = build_set_sleep_time(1, 0xFFFF);
	assert_eq!(
		[b[2], b[3], b[5], b[6], b[7], b[8]],
		[2, 3, 7, 1, 0xFF, 0xFF]
	);
	assert_eq!(build_set_sleep_time(1, 1800)[7..9], [0x07, 0x08]);
}

#[test]
fn dpi_stage_packet_matches_hub() {
	let stages = [
		(400, 400),
		(800, 800),
		(1600, 1600),
		(12345, 50),
		(6400, 6400),
		(50000, 15535),
	];
	let b = build_set_dpi_stages(2, &stages);
	assert_eq!(b[2..8], [0x02, 0x1A, 0x01, 0x01, 0x02, 0x06]);
	assert_eq!(
		b[8..32],
		[
			0x01, 0x90, 0x01, 0x90, 0x03, 0x20, 0x03, 0x20, 0x06, 0x40, 0x06, 0x40, 0x30, 0x39,
			0x00, 0x32, 0x19, 0x00, 0x19, 0x00, 0xC3, 0x50, 0x3C, 0xAF
		]
	);
}

#[test]
fn dpi_stage_count_is_respected() {
	let mut r = [0u8; 64];
	r[7] = 4;
	for i in 0..6 {
		r[8 + i * 4..10 + i * 4].copy_from_slice(&(400u16 * (i as u16 + 1)).to_be_bytes());
	}
	assert_eq!(parse_dpi_stages(&r, 1).len(), 4);
}

#[test]
fn bool_battery_sn_match_hub() {
	let mut r = [0u8; 64];
	r[7] = 2;
	assert!(!resp_bool(&r, 1));
	r[7] = 1;
	assert!(resp_bool(&r, 1));
	let mut b = [0u8; 64];
	b[6] = 2;
	b[7] = 55;
	assert_eq!(parse_battery(&b, 1), Some((55, false)));
	b[6] = 1;
	assert_eq!(parse_battery(&b, 1), Some((55, true)));
	b[7] = 100;
	assert_eq!(parse_battery(&b, 1), Some((99, true)));
	b[6] = 2;
	assert_eq!(parse_battery(&b, 1), Some((100, false)));
	b[7] = 0;
	assert_eq!(parse_battery(&b, 1), None);
	let mut s = [0u8; 64];
	s[8..30].copy_from_slice(b"WL1234567890ABCDEFGHIJ");
	assert_eq!(parse_sn(&s, 1), "WL1234567890ABC");
}

#[test]
fn fixed_commands_match_hub() {
	assert_eq!(hdr(&build_set_profile_id(2)), [2, 1, 0, 5, 2, 0]);
	assert_eq!(hdr(&build_get_battery()), [2, 2, 0, 0x83, 0, 0]);
	assert_eq!(hdr(&build_get_sn()), [2, 0x14, 0, 0x82, 0, 0]);
	assert_eq!(hdr(&build_get_firmware(0)), [0, 0x10, 0, 0x81, 0, 0]);
	assert_eq!(hdr(&build_factory_reset()), [2, 2, 0, 0, 0xC0, 1]);
	assert_eq!(hdr(&build_enter_bl(1)), [1, 1, 0, 0, 0xB0, 0]);
	assert_eq!(hdr(&build_get_paired_pid()), [1, 6, 0, 0x8B, 2, 0]);
	assert_eq!(hdr(&build_reset_dongle_defaults(1)), [1, 2, 0, 0, 0xC0, 2]);
	assert_eq!(hdr(&build_reset_receiver()), [1, 0, 0, 0, 0xC0, 0]);
}

#[test]
fn firmware_offsets_match_hub() {
	let mut r = [0u8; 64];
	r[0] = 0xA1;
	r[4] = 0x00;
	r[5] = 0x81;
	r[6] = 0;
	r[7] = 1;
	r[8] = 2;
	r[9] = 30;
	assert_eq!(parse_firmware(&r, 1), "0.1.2.30");
	let mut r0 = [0u8; 64];
	r0[6] = 0x81;
	r0[7] = 9;
	r0[8] = 8;
	r0[9] = 7;
	r0[10] = 6;
	assert_eq!(parse_firmware(&r0, 0), "9.8.7.6");
}

#[test]
fn unsupported_error_is_recognised_through_context() {
	let e: anyhow::Error = Unsupported { page: 4, cmd: 0x81 }.into();
	assert_eq!(
		e.to_string(),
		"command not supported by this device or firmware (page 0x04 cmd 0x81)"
	);
	let wrapped = e.context("reading macros");
	assert!(is_unsupported(&wrapped));
	assert!(!is_unsupported(&anyhow::anyhow!("other failure")));
}
