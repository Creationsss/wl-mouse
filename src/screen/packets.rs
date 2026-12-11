const PAGE_LCD: u8 = 0x05;
const PAGE_AUDIO: u8 = 0x06;
pub(super) const STD_SIZE: usize = 64;
pub(super) const WIDE_SIZE: usize = 512;
const STD_CHUNK: usize = 32;
const WIDE_CHUNK: usize = 496;

fn lcd_pkt(size: usize, len: u8, page: u8, cmd: u8) -> Vec<u8> {
	let mut v = vec![0u8; size];
	v[2] = 0;
	v[3] = len;
	v[4] = page;
	v[5] = cmd;
	v
}

pub fn build_get_state(size: usize) -> Vec<u8> {
	lcd_pkt(size, 1, PAGE_LCD, 0x86)
}

pub fn build_set_state(size: usize, on: bool) -> Vec<u8> {
	let mut v = lcd_pkt(size, 1, PAGE_LCD, 0x06);
	v[6] = on as u8;
	v
}

pub fn build_get_default(size: usize) -> Vec<u8> {
	lcd_pkt(size, 1, PAGE_LCD, 0x8A)
}

pub fn build_set_default(size: usize, value: u8) -> Vec<u8> {
	let mut v = lcd_pkt(size, 1, PAGE_LCD, 0x0A);
	v[6] = value;
	v
}

pub fn build_get_touch_link(size: usize) -> Vec<u8> {
	let mut v = lcd_pkt(size, 3, PAGE_LCD, 0x8C);
	v[7] = 1;
	v
}

pub fn build_set_touch_link(size: usize, on: bool) -> Vec<u8> {
	let mut v = lcd_pkt(size, 3, PAGE_LCD, 0x0C);
	v[6] = on as u8;
	v[7] = 1;
	v[8] = 2;
	v
}

pub fn build_get_mic() -> Vec<u8> {
	lcd_pkt(STD_SIZE, 1, PAGE_AUDIO, 0x80)
}

pub fn build_set_mic(on: bool) -> Vec<u8> {
	let mut v = lcd_pkt(STD_SIZE, 1, PAGE_AUDIO, 0x00);
	v[6] = on as u8;
	v
}

pub fn build_delete_images(size: usize) -> Vec<u8> {
	let mut v = lcd_pkt(size, 1, PAGE_LCD, 0x09);
	v[6] = 2;
	v
}

pub fn build_locate_image(size: usize, slot: u8) -> Vec<u8> {
	let mut v = lcd_pkt(size, 1, PAGE_LCD, 0x04);
	v[6] = slot;
	v
}

pub fn build_image_to_fw_check(size: usize) -> Vec<u8> {
	let mut v = lcd_pkt(size, 5, PAGE_LCD, 0x80);
	v[10] = 9;
	v
}

pub fn build_update_finish(size: usize) -> Vec<u8> {
	lcd_pkt(size, 1, PAGE_LCD, 0x05)
}

pub fn build_image_packets(size: usize, w: u16, h: u16, ty: u8, data: &[u8]) -> Vec<Vec<u8>> {
	let chunk = if size == WIDE_SIZE {
		WIDE_CHUNK
	} else {
		STD_CHUNK
	};
	let mut out = Vec::with_capacity(data.len() / chunk + 2);
	let mut head = lcd_pkt(size, 13, PAGE_LCD, 0x00);
	head[10..14].copy_from_slice(&(data.len() as u32).to_be_bytes());
	head[14..16].copy_from_slice(&w.to_be_bytes());
	head[16..18].copy_from_slice(&h.to_be_bytes());
	head[18] = ty;
	out.push(head);
	for (k, part) in data.chunks(chunk).enumerate() {
		let mut p = lcd_pkt(size, (4 + part.len()).min(255) as u8, PAGE_LCD, 0x00);
		let off = (9 + k * chunk) as u32;
		p[6..10].copy_from_slice(&off.to_be_bytes());
		p[10..10 + part.len()].copy_from_slice(part);
		out.push(p);
	}
	out
}

pub fn lcd_value(resp: &[u8], h: u8) -> u8 {
	resp[7 - h as usize]
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn lcd_command_bytes() {
		assert_eq!(&build_get_state(64)[..7], &[0, 0, 0, 1, 5, 0x86, 0]);
		assert_eq!(&build_set_state(64, true)[..7], &[0, 0, 0, 1, 5, 0x06, 1]);
		assert_eq!(build_set_state(512, false).len(), 512);
		assert_eq!(&build_get_default(64)[..7], &[0, 0, 0, 1, 5, 0x8A, 0]);
		assert_eq!(&build_set_default(64, 3)[..7], &[0, 0, 0, 1, 5, 0x0A, 3]);
		assert_eq!(
			&build_get_touch_link(64)[..9],
			&[0, 0, 0, 3, 5, 0x8C, 0, 1, 0]
		);
		assert_eq!(
			&build_set_touch_link(64, true)[..10],
			&[0, 0, 0, 3, 5, 0x0C, 1, 1, 2, 0]
		);
		assert_eq!(&build_get_mic()[..7], &[0, 0, 0, 1, 6, 0x80, 0]);
		assert_eq!(&build_set_mic(true)[..7], &[0, 0, 0, 1, 6, 0x00, 1]);
		assert_eq!(&build_delete_images(512)[..7], &[0, 0, 0, 1, 5, 0x09, 2]);
		assert_eq!(&build_locate_image(64, 2)[..7], &[0, 0, 0, 1, 5, 0x04, 2]);
		assert_eq!(
			&build_image_to_fw_check(64)[..12],
			&[0, 0, 0, 5, 5, 0x80, 0, 0, 0, 0, 9, 0]
		);
		assert_eq!(&build_update_finish(64)[..7], &[0, 0, 0, 1, 5, 0x05, 0]);
	}

	#[test]
	fn lcd_value_offset() {
		let mut r = vec![0u8; 64];
		r[6] = 3;
		assert_eq!(lcd_value(&r, 1), 3);
	}

	#[test]
	fn image_packets_64() {
		let data: Vec<u8> = (0..70u8).collect();
		let p = build_image_packets(64, 360, 360, 1, &data);
		assert_eq!(p.len(), 4);
		assert_eq!(
			&p[0][..20],
			&[0, 0, 0, 13, 5, 0, 0, 0, 0, 0, 0, 0, 0, 70, 0x01, 0x68, 0x01, 0x68, 1, 0]
		);
		assert_eq!(&p[1][..10], &[0, 0, 0, 36, 5, 0, 0, 0, 0, 9]);
		assert_eq!(&p[1][10..42], &data[..32]);
		assert_eq!(&p[2][..10], &[0, 0, 0, 36, 5, 0, 0, 0, 0, 41]);
		assert_eq!(&p[3][..10], &[0, 0, 0, 10, 5, 0, 0, 0, 0, 73]);
		assert_eq!(&p[3][10..16], &data[64..70]);
		assert!(p[3][16..].iter().all(|&b| b == 0));
		assert!(p.iter().all(|x| x.len() == 64));
	}

	#[test]
	fn image_packets_512_exact_multiple() {
		let data = vec![0xAB; 992];
		let p = build_image_packets(512, 320, 170, 3, &data);
		assert_eq!(p.len(), 3);
		assert_eq!(&p[0][10..19], &[0, 0, 0x03, 0xE0, 0x01, 0x40, 0, 0xAA, 3]);
		assert_eq!(&p[1][..10], &[0, 0, 0, 255, 5, 0, 0, 0, 0, 9]);
		assert_eq!(&p[2][6..10], &[0, 0, 0x01, 0xF9]);
		assert!(p[2][10..506].iter().all(|&b| b == 0xAB));
		assert!(p[2][506..].iter().all(|&b| b == 0));
		let small = build_image_packets(512, 1, 1, 2, &[1, 2, 3]);
		assert_eq!(small[1][3], 7);
	}
}
