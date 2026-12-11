use super::*;
use crate::bootloader::chunk_addr;

fn bytes(p: &[u8], n: usize) -> Vec<u8> {
	p[..n].to_vec()
}

#[test]
fn simple_packets_match_hub() {
	assert_eq!(bytes(&pkt_enter_bl(1), 8), [0, 0, 1, 1, 0, 0, 0xB0, 0]);
	assert_eq!(bytes(&pkt_exit_bl(0), 8), [0, 0, 0, 1, 0xB0, 4, 0xB0, 0]);
	assert_eq!(bytes(&pkt_exit_normal(0), 8), [0, 0, 0, 1, 0xB0, 4, 1, 0]);
	assert_eq!(bytes(&pkt_bl_version(1), 8), [0, 0, 1, 6, 0xB0, 0x80, 0, 0]);
	assert_eq!(bytes(&pkt_erase(1), 8), [0, 0, 1, 8, 0xB0, 1, 0, 0]);
	assert_eq!(
		bytes(&pkt_app_version(1), 8),
		[0, 0, 1, 0x10, 0, 0x81, 0, 0]
	);
	assert_eq!(bytes(&pkt_default_device(), 8), [0, 0, 2, 2, 0, 0, 0xC0, 1]);
	assert_eq!(
		bytes(&pkt_default_huan_dongle(), 8),
		[0, 0, 0, 2, 0, 0, 0xC0, 2]
	);
	assert!(pkt_exit_bl(0)[8..].iter().all(|b| *b == 0));
}

fn hub_program_packets(data: &[u8], base: u32) -> Vec<Vec<u8>> {
	let n16 = data.len().div_ceil(16);
	let mut b: Vec<usize> = vec![16; n16];
	if !data.len().is_multiple_of(16) {
		*b.last_mut().unwrap() = data.len() % 16;
	}
	let addrs: Vec<u32> = (0..n16).map(|i| base + 16 * i as u32).collect();
	let even = b.len().is_multiple_of(2);
	let count = b.len().div_ceil(2);
	let mut out = Vec::new();
	let (mut c, mut d) = (0usize, 0usize);
	for f in 0..count {
		let mut l = [0u8; 32 + 11];
		let o = if even || f < count - 1 {
			let o = b[f * 2] + b[f * 2 + 1];
			l[3] = (o + 5) as u8;
			l[4] = 176;
			l[5] = 2;
			l[6] = o as u8;
			l[7..11].copy_from_slice(&addrs[d].to_be_bytes());
			d += if o.is_multiple_of(16) { o / 16 } else { 2 };
			o
		} else {
			let o = *b.last().unwrap();
			l[3] = (o + 5) as u8;
			l[4] = 176;
			l[5] = 2;
			l[6] = o as u8;
			l[7..11].copy_from_slice(&addrs[d].to_be_bytes());
			o
		};
		for u in 0..o {
			if c + u < data.len() {
				l[11 + u] = data[c + u];
			}
		}
		c += o;
		let mut u = [0u8; 65];
		u[1..o + 12].copy_from_slice(&l[..o + 11]);
		for x in u.iter_mut().skip(12) {
			*x ^= 85;
		}
		out.push(u[1..].to_vec());
	}
	out
}

#[test]
fn program_packets_match_hub_builder() {
	for len in [1usize, 15, 16, 17, 31, 32, 33, 48, 64, 100, 1000] {
		let data: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
		let base = 0x0001_7000;
		let hub = hub_program_packets(&data, base);
		let ours: Vec<Vec<u8>> = data
			.chunks(PROGRAM_CHUNK)
			.enumerate()
			.map(|(i, c)| {
				let mut p = pkt_program(0, chunk_addr(base, i, 32).unwrap(), c);
				p[2] = 0;
				p.to_vec()
			})
			.collect();
		assert_eq!(ours, hub, "len {len}");
	}
}

#[test]
fn program_packet_layout() {
	let p = pkt_program(1, 0x0800_1020, &[0x00, 0xFF, 0x55]);
	assert_eq!(
		bytes(&p, 15),
		[0, 0, 1, 8, 0xB0, 2, 3, 0x08, 0x00, 0x10, 0x20, 0x55, 0xAA, 0x00, 0x55]
	);
	assert!(p[14..].iter().all(|b| *b == 0x55));
}

#[test]
fn verify_packet_layout() {
	let p = pkt_verify(1, 0x1234_5678);
	assert_eq!(
		bytes(&p, 12),
		[0, 0, 1, 32, 0xB0, 0x83, 32, 0x12, 0x34, 0x56, 0x78, 0]
	);
}

fn echo_resp(req: &Pkt, status: u8) -> Pkt {
	let mut r = *req;
	r[0] = status;
	r
}

#[test]
fn classify_program_acks() {
	let p = pkt_program(0, 0x7000, &[1, 2, 3, 4]);
	assert_eq!(classify(&p, &echo_resp(&p, 0xA1), 1, Some(&p)), Ack::Done);
	assert_eq!(classify(&p, &echo_resp(&p, 0x02), 1, Some(&p)), Ack::Done);
	assert_eq!(
		classify(&p, &echo_resp(&p, 0xA0), 1, Some(&p)),
		Ack::Pending
	);
	assert_eq!(
		classify(&p, &echo_resp(&p, 0x00), 1, Some(&p)),
		Ack::Pending
	);
	assert_eq!(classify(&p, &echo_resp(&p, 0xA2), 1, Some(&p)), Ack::Resend);
	assert_eq!(
		classify(&p, &echo_resp(&p, 0x05), 1, Some(&p)),
		Ack::Fatal(5)
	);
	let mut bad_addr = echo_resp(&p, 0xA1);
	bad_addr[10] ^= 1;
	assert_eq!(classify(&p, &bad_addr, 1, Some(&p)), Ack::Resend);
	let mut bad_data = echo_resp(&p, 0xA1);
	bad_data[12] ^= 1;
	assert_eq!(classify(&p, &bad_data, 1, Some(&p)), Ack::Resend);
	let mut pad_differs = echo_resp(&p, 0xA1);
	pad_differs[40] = 0;
	assert_eq!(classify(&p, &pad_differs, 1, Some(&p)), Ack::Done);
	let mut wrong_cmd = echo_resp(&p, 0xA1);
	wrong_cmd[5] = 0x80;
	assert_eq!(classify(&p, &wrong_cmd, 1, Some(&p)), Ack::Resend);
	let mut shifted = [0u8; REPORT_SIZE];
	shifted[1] = 0xA1;
	shifted[2..].copy_from_slice(&p[1..63]);
	assert_eq!(classify(&p, &shifted, 0, Some(&p)), Ack::Done);
}

#[test]
fn verify_ack_and_payload() {
	let data = [9u8, 8, 7];
	let prog = pkt_program(1, 0x100, &data);
	let req = pkt_verify(1, 0x100);
	let mut r = prog;
	r[0] = 0xA1;
	r[5] = BL_CMD_VERIFY;
	assert_eq!(classify(&req, &r, 1, Some(&prog)), Ack::Done);
	assert_eq!(verify_payload(&r, 1, 3), data.to_vec());
	r[11] ^= 0xFF;
	assert_eq!(classify(&req, &r, 1, Some(&prog)), Ack::Resend);
}

#[test]
fn erase_ack_requires_cmd_echo() {
	let p = pkt_erase(0);
	let mut r = [0u8; REPORT_SIZE];
	r[0] = 0xA1;
	r[4] = 0xB0;
	r[5] = 0x80;
	assert_eq!(classify(&p, &r, 1, None), Ack::Resend);
	r[5] = 0x01;
	assert_eq!(classify(&p, &r, 1, None), Ack::Done);
}

#[test]
fn bl_version_strict() {
	let mut r = [0u8; REPORT_SIZE];
	r[0] = 0xA1;
	r[4] = 0xB0;
	r[5] = 0x80;
	r[8..12].copy_from_slice(&[0xB1, 0x00, 0x02, 0x05]);
	let (h, v) = parse_bl_version(&r).unwrap();
	assert_eq!(h, 1);
	assert_eq!(fmt_bl_version(v), "b1.00.02.05");
	assert!(is_bl_version(v));
	r[8..12].copy_from_slice(&[1, 0, 11, 2]);
	let (_, v) = parse_bl_version(&r).unwrap();
	assert_eq!(fmt_bl_version(v), "1.00.0b.02");
	assert!(!is_bl_version(v));
	r[5] = 0x81;
	assert!(parse_bl_version(&r).is_none());
	let mut s = [0u8; REPORT_SIZE];
	s[1] = 0x02;
	s[5] = 0xB0;
	s[6] = 0x80;
	s[9..13].copy_from_slice(&[0xB0, 1, 2, 3]);
	assert_eq!(parse_bl_version(&s), Some((0, [0xB0, 1, 2, 3])));
	assert!(parse_bl_version(&[0u8; REPORT_SIZE]).is_none());
}

#[test]
fn app_version_parse() {
	let mut r = [0u8; REPORT_SIZE];
	r[0] = 0xA1;
	r[5] = 0x81;
	r[6..10].copy_from_slice(&[1, 0, 2, 13]);
	assert_eq!(parse_app_version(&r), Some([1, 0, 2, 13]));
	let mut s = [0u8; REPORT_SIZE];
	s[1] = 0xA1;
	s[6] = 0x81;
	s[7..11].copy_from_slice(&[0, 0, 15, 0]);
	assert_eq!(parse_app_version(&s), Some([0, 0, 15, 0]));
	r[6..10].copy_from_slice(&[0, 0, 0, 0]);
	assert_eq!(parse_app_version(&r), None);
	r[0] = 0xA0;
	r[6] = 1;
	assert_eq!(parse_app_version(&r), None);
}
