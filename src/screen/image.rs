use anyhow::{bail, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImgFormat {
	Png,
	Jpeg,
	Gif,
	Bmp,
	Ppm,
	Other,
}

pub fn sniff(data: &[u8]) -> ImgFormat {
	if data.starts_with(b"\x89PNG\r\n\x1a\n") {
		ImgFormat::Png
	} else if data.starts_with(&[0xFF, 0xD8]) {
		ImgFormat::Jpeg
	} else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
		ImgFormat::Gif
	} else if data.starts_with(b"BM") {
		ImgFormat::Bmp
	} else if data.starts_with(b"P6") {
		ImgFormat::Ppm
	} else {
		ImgFormat::Other
	}
}

pub fn png_dims(d: &[u8]) -> Option<(u32, u32)> {
	if d.len() < 24 || &d[12..16] != b"IHDR" {
		return None;
	}
	Some((
		u32::from_be_bytes(d[16..20].try_into().ok()?),
		u32::from_be_bytes(d[20..24].try_into().ok()?),
	))
}

pub fn gif_dims(d: &[u8]) -> Option<(u32, u32)> {
	if d.len() < 10 {
		return None;
	}
	Some((
		u16::from_le_bytes([d[6], d[7]]) as u32,
		u16::from_le_bytes([d[8], d[9]]) as u32,
	))
}

pub fn jpeg_dims(d: &[u8]) -> Option<(u32, u32)> {
	let mut i = 2usize;
	while i + 4 <= d.len() {
		if d[i] != 0xFF {
			return None;
		}
		let m = d[i + 1];
		if m == 0xFF {
			i += 1;
			continue;
		}
		if m == 0x01 || (0xD0..=0xD7).contains(&m) {
			i += 2;
			continue;
		}
		let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
		let sof = (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC);
		if sof {
			if i + 9 > d.len() {
				return None;
			}
			let h = u16::from_be_bytes([d[i + 5], d[i + 6]]) as u32;
			let w = u16::from_be_bytes([d[i + 7], d[i + 8]]) as u32;
			return Some((w, h));
		}
		if m == 0xD9 || m == 0xDA {
			return None;
		}
		i += 2 + len;
	}
	None
}

pub fn decode_ppm(d: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
	let mut fields: Vec<u32> = Vec::new();
	let mut i = 2usize;
	while fields.len() < 3 {
		while i < d.len() && d[i].is_ascii_whitespace() {
			i += 1;
		}
		if i < d.len() && d[i] == b'#' {
			while i < d.len() && d[i] != b'\n' {
				i += 1;
			}
			continue;
		}
		let s = i;
		while i < d.len() && d[i].is_ascii_digit() {
			i += 1;
		}
		if s == i {
			bail!("malformed PPM header");
		}
		fields.push(std::str::from_utf8(&d[s..i])?.parse()?);
	}
	i += 1;
	let (w, h, max) = (fields[0], fields[1], fields[2]);
	if max != 255 {
		bail!("only 8-bit PPM (maxval 255) is supported");
	}
	let n = (w as usize)
		.checked_mul(h as usize)
		.and_then(|p| p.checked_mul(3))
		.filter(|n| i.checked_add(*n).is_some_and(|end| end <= d.len()));
	let Some(n) = n else {
		bail!("truncated PPM data");
	};
	Ok((w, h, d[i..i + n].to_vec()))
}

pub fn decode_bmp(d: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
	if d.len() < 54 {
		bail!("truncated BMP header");
	}
	let rd32 = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
	let off = rd32(10) as usize;
	let w = rd32(18) as i32;
	let hraw = rd32(22) as i32;
	let bpp = u16::from_le_bytes([d[28], d[29]]);
	let comp = rd32(30);
	if w <= 0 || hraw == 0 {
		bail!("invalid BMP dimensions");
	}
	if !(bpp == 24 && comp == 0) && !(bpp == 32 && (comp == 0 || comp == 3)) {
		bail!("only uncompressed 24-bit or 32-bit BMP is supported");
	}
	let (w, h) = (w as usize, hraw.unsigned_abs() as usize);
	let bytes = (bpp / 8) as usize;
	let stride = (w * bytes).div_ceil(4) * 4;
	let fits = stride
		.checked_mul(h)
		.and_then(|n| n.checked_add(off))
		.is_some_and(|end| end <= d.len());
	if !fits {
		bail!("truncated BMP data");
	}
	let mut rgb = Vec::with_capacity(w * h * 3);
	for y in 0..h {
		let row = if hraw > 0 { h - 1 - y } else { y };
		let base = off + row * stride;
		for x in 0..w {
			let p = base + x * bytes;
			rgb.extend_from_slice(&[d[p + 2], d[p + 1], d[p]]);
		}
	}
	Ok((w as u32, h as u32, rgb))
}

pub fn rgb_to_rgb565(rgb: &[u8]) -> Vec<u8> {
	let mut out = Vec::with_capacity(rgb.len() / 3 * 2);
	for px in rgb.chunks_exact(3) {
		let v = ((px[0] as u16 >> 3) << 11) | ((px[1] as u16 >> 2) << 5) | (px[2] as u16 >> 3);
		out.extend_from_slice(&v.to_be_bytes());
	}
	out
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;

	#[test]
	fn rgb565_conversion() {
		assert_eq!(rgb_to_rgb565(&[255, 255, 255]), vec![0xFF, 0xFF]);
		assert_eq!(rgb_to_rgb565(&[255, 0, 0]), vec![0xF8, 0x00]);
		assert_eq!(rgb_to_rgb565(&[0, 255, 0]), vec![0x07, 0xE0]);
		assert_eq!(rgb_to_rgb565(&[0, 0, 255]), vec![0x00, 0x1F]);
	}

	pub(in crate::screen) fn png_header(w: u32, h: u32) -> Vec<u8> {
		let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
		v.extend_from_slice(&w.to_be_bytes());
		v.extend_from_slice(&h.to_be_bytes());
		v.extend_from_slice(&[8, 6, 0, 0, 0]);
		v
	}

	pub(in crate::screen) fn jpeg_header(w: u16, h: u16) -> Vec<u8> {
		let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xC0, 0, 11, 8];
		v.extend_from_slice(&h.to_be_bytes());
		v.extend_from_slice(&w.to_be_bytes());
		v.extend_from_slice(&[1, 1, 0x11, 0]);
		v
	}

	pub(in crate::screen) fn gif_header(w: u16, h: u16) -> Vec<u8> {
		let mut v = b"GIF89a".to_vec();
		v.extend_from_slice(&w.to_le_bytes());
		v.extend_from_slice(&h.to_le_bytes());
		v.extend_from_slice(&[0, 0, 0]);
		v
	}

	#[test]
	fn header_dims() {
		assert_eq!(png_dims(&png_header(320, 170)), Some((320, 170)));
		assert_eq!(jpeg_dims(&jpeg_header(320, 170)), Some((320, 170)));
		assert_eq!(gif_dims(&gif_header(224, 224)), Some((224, 224)));
		assert_eq!(sniff(&jpeg_header(1, 1)), ImgFormat::Jpeg);
	}

	#[test]
	fn bmp_decode_bottom_up() {
		let mut d = vec![0u8; 54];
		d[0] = b'B';
		d[1] = b'M';
		d[10] = 54;
		d[14] = 40;
		d[18] = 1;
		d[22] = 2;
		d[26] = 1;
		d[28] = 24;
		d.extend_from_slice(&[0, 0, 255, 0]);
		d.extend_from_slice(&[255, 0, 0, 0]);
		let (w, h, rgb) = decode_bmp(&d).unwrap();
		assert_eq!((w, h), (1, 2));
		assert_eq!(rgb, vec![0, 0, 255, 255, 0, 0]);
	}

	#[test]
	fn huge_dimensions_are_rejected() {
		let mut d = vec![0u8; 54];
		d[0] = b'B';
		d[1] = b'M';
		d[10] = 0xFF;
		d[11] = 0xFF;
		d[12] = 0xFF;
		d[13] = 0xFF;
		d[18..22].copy_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
		d[22..26].copy_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
		d[28] = 32;
		assert!(decode_bmp(&d).is_err());
		assert!(decode_ppm(b"P6 4294967295 4294967295 255\n").is_err());
	}
}
