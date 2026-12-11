use anyhow::{bail, Context, Result};

pub const MAX_IMAGE_SIZE: usize = 4 * 1024 * 1024;
pub const MAX_GAP: u32 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexImage {
	pub base: u32,
	pub data: Vec<u8>,
}

fn decode_line(line: &str, lineno: usize) -> Result<Vec<u8>> {
	let Some(hex) = line.strip_prefix(':') else {
		bail!("line {lineno}: not an Intel HEX record");
	};
	if !hex.is_ascii() || hex.len() % 2 != 0 {
		bail!("line {lineno}: odd length or non-ASCII record");
	}
	let bytes: Vec<u8> = (0..hex.len() / 2)
		.map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16))
		.collect::<Result<_, _>>()
		.with_context(|| format!("line {lineno}: invalid hex digit"))?;
	if bytes.len() < 5 {
		bail!("line {lineno}: truncated record");
	}
	if bytes.len() != bytes[0] as usize + 5 {
		bail!("line {lineno}: record length mismatch");
	}
	if bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0 {
		bail!("line {lineno}: checksum error");
	}
	Ok(bytes)
}

fn strip_bom(text: &str) -> &str {
	text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub fn parse_str(text: &str) -> Result<HexImage> {
	let text = strip_bom(text);
	let mut offset: u32 = 0;
	let mut records: Vec<(u32, Vec<u8>)> = Vec::new();
	let mut eof = false;

	for (i, line) in text.lines().enumerate() {
		let lineno = i + 1;
		let line = line.trim();
		if line.is_empty() {
			continue;
		}
		if eof {
			bail!("line {lineno}: data after end-of-file record");
		}
		let bytes = decode_line(line, lineno)?;
		let len = bytes[0] as usize;
		let addr = u16::from_be_bytes([bytes[1], bytes[2]]) as u32;
		let data = &bytes[4..4 + len];
		match bytes[3] {
			0x00 => {
				if len == 0 {
					continue;
				}
				let start = offset
					.checked_add(addr)
					.with_context(|| format!("line {lineno}: address overflow"))?;
				start
					.checked_add(len as u32)
					.with_context(|| format!("line {lineno}: address overflow"))?;
				records.push((start, data.to_vec()));
			}
			0x01 => {
				if len != 0 {
					bail!("line {lineno}: malformed end-of-file record");
				}
				eof = true;
			}
			0x02 => {
				if len != 2 {
					bail!("line {lineno}: malformed segment address record");
				}
				offset = (u16::from_be_bytes([data[0], data[1]]) as u32) << 4;
			}
			0x04 => {
				if len != 2 {
					bail!("line {lineno}: malformed linear address record");
				}
				offset = (u16::from_be_bytes([data[0], data[1]]) as u32) << 16;
			}
			0x03 | 0x05 => {
				if len != 4 {
					bail!("line {lineno}: malformed start address record");
				}
			}
			t => bail!("line {lineno}: unknown record type {t:#04x}"),
		}
	}
	if !eof {
		bail!("missing end-of-file record (truncated download?)");
	}
	flatten(records)
}

fn flatten(mut records: Vec<(u32, Vec<u8>)>) -> Result<HexImage> {
	if records.is_empty() {
		bail!("no data records in hex file");
	}
	records.sort_by_key(|(a, _)| *a);
	let base = records[0].0;
	let mut end = base;
	for (addr, data) in &records {
		if *addr < end {
			bail!("overlapping data records at {addr:#x}");
		}
		if addr - end > MAX_GAP {
			bail!(
				"gap of {} bytes before {addr:#x} in firmware image",
				addr - end
			);
		}
		end = u32::try_from(data.len())
			.ok()
			.and_then(|n| addr.checked_add(n))
			.with_context(|| {
				format!("data record at {addr:#x} runs past the 4 GiB address space")
			})?;
		if (end - base) as usize > MAX_IMAGE_SIZE {
			bail!("firmware image larger than {MAX_IMAGE_SIZE} bytes");
		}
	}
	let mut out = vec![0u8; (end - base) as usize];
	for (addr, data) in records {
		let i = (addr - base) as usize;
		out[i..i + data.len()].copy_from_slice(&data);
	}
	Ok(HexImage { base, data: out })
}

pub fn hub_flatten(text: &str) -> Option<HexImage> {
	let text = strip_bom(text);
	let mut elas: Vec<u32> = Vec::new();
	let mut first_addr: Option<u32> = None;
	let mut out: Vec<u8> = Vec::new();
	let mut h: u32 = 0;
	let mut prev_len: usize = 0;
	let mut prev_rec_len: usize = 16;
	for line in text.lines() {
		let line = line.trim();
		if !line.starts_with(':') {
			continue;
		}
		let bytes = decode_line(line, 0).ok()?;
		let len = bytes[0] as usize;
		let rtype = bytes[3];
		if rtype == 0x04 {
			elas.push(u16::from_be_bytes([bytes[4], bytes[5]]) as u32);
			continue;
		}
		let u = u16::from_be_bytes([bytes[1], bytes[2]]) as u32;
		if u == 0 {
			h = 0;
		}
		if h == 0 {
			h = u;
		} else {
			let p = u as i64 - h as i64;
			if p != 16 {
				let pad = (p - prev_len as i64).max(0) as usize;
				out.resize(out.len() + pad, 0);
			} else if prev_rec_len != 16 {
				out.resize(out.len() + 16usize.saturating_sub(prev_rec_len), 0);
			}
			h = u;
		}
		prev_rec_len = len;
		if rtype == 0x01 {
			break;
		}
		if rtype == 0x00 {
			out.extend_from_slice(&bytes[4..4 + len]);
			prev_len = len;
			if first_addr.is_none() {
				first_addr = Some(u);
			}
		}
	}
	let base = first_addr? + (elas.first().copied().unwrap_or(0) << 16);
	Some(HexImage { base, data: out })
}

pub fn matches_hub(text: &str, image: &HexImage) -> bool {
	hub_flatten(text).is_some_and(|h| h == *image)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rec(len: u8, addr: u16, t: u8, data: &[u8]) -> String {
		let mut b = vec![len, (addr >> 8) as u8, addr as u8, t];
		b.extend_from_slice(data);
		let sum = b.iter().fold(0u8, |a, x| a.wrapping_add(*x));
		b.push(sum.wrapping_neg());
		format!(
			":{}",
			b.iter().map(|x| format!("{x:02X}")).collect::<String>()
		)
	}

	fn eof() -> String {
		":00000001FF".to_string()
	}

	#[test]
	fn simple_image() {
		let text = [
			rec(2, 0, 4, &[0x00, 0x01]),
			rec(4, 0x1000, 0, &[1, 2, 3, 4]),
			rec(2, 0x1006, 0, &[7, 8]),
			eof(),
		]
		.join("\r\n");
		let img = parse_str(&text).unwrap();
		assert_eq!(img.base, 0x11000);
		assert_eq!(img.data, vec![1, 2, 3, 4, 0, 0, 7, 8]);
	}

	#[test]
	fn bom_and_trailing_blank_lines() {
		let text = format!("\u{feff}{}\n{}\n\n  \n", rec(1, 0x10, 0, &[0xAA]), eof());
		let img = parse_str(&text).unwrap();
		assert_eq!(img.base, 0x10);
		assert_eq!(img.data, vec![0xAA]);
	}

	#[test]
	fn rejects_malformed() {
		let data = rec(1, 0, 0, &[1]);
		assert!(parse_str(&data).is_err());
		assert!(parse_str(&format!("{data}\n{}\n{}", eof(), eof())).is_err());
		assert!(parse_str(&format!("{data}\n{}\n{data}", eof())).is_err());
		assert!(parse_str(&format!("junk\n{data}\n{}", eof())).is_err());
		assert!(parse_str(&format!("{data}0\n{}", eof())).is_err());
		assert!(parse_str(&format!(":0100000001FF\n{}", eof())).is_err());
		assert!(parse_str(&format!(":01000000ZZ00\n{}", eof())).is_err());
		assert!(parse_str(&format!("{}\n{data}\n{}", rec(1, 0, 4, &[1]), eof())).is_err());
		assert!(parse_str(&format!("{}\n{data}\n{}", rec(1, 0, 2, &[1]), eof())).is_err());
		assert!(parse_str(&format!("{}\n{}", rec(1, 0, 6, &[1]), eof())).is_err());
		assert!(parse_str(&eof()).is_err());
		assert!(parse_str(":00000001FE").is_err());
		assert!(parse_str(&format!(":01000001\n{}", eof())).is_err());
	}

	#[test]
	fn rejects_gaps_overlaps_and_huge() {
		let gap = [
			rec(1, 0, 0, &[1]),
			rec(2, 0, 4, &[0x00, 0x02]),
			rec(1, 0, 0, &[1]),
			eof(),
		]
		.join("\n");
		assert!(parse_str(&gap).is_err());
		let overlap = [rec(2, 0, 0, &[1, 2]), rec(1, 1, 0, &[3]), eof()].join("\n");
		assert!(parse_str(&overlap).is_err());
		let mut big: Vec<String> = Vec::new();
		for seg in 0..=64u16 {
			big.push(rec(2, 0, 4, &seg.to_be_bytes()));
			for a in (0..0x10000u32).step_by(0x8000) {
				big.push(rec(1, a as u16, 0, &[0]));
			}
		}
		big.push(eof());
		assert!(parse_str(&big.join("\n")).is_err());
	}

	#[test]
	fn rejects_address_overflow() {
		let text = [
			rec(2, 0, 4, &[0xFF, 0xFF]),
			rec(4, 0xFFFE, 0, &[1, 2, 3, 4]),
			eof(),
		]
		.join("\n");
		assert!(parse_str(&text).is_err());
	}

	#[test]
	fn hub_flatten_matches_contiguous() {
		let text = [
			rec(2, 0, 4, &[0x08, 0x01]),
			rec(16, 0xFFF0, 0, &[0x11; 16]),
			rec(2, 0, 4, &[0x08, 0x02]),
			rec(16, 0x0000, 0, &[0x22; 16]),
			rec(8, 0x0010, 0, &[0x33; 8]),
			rec(4, 0x0020, 0, &[0x44; 4]),
			rec(4, 0, 5, &[0, 0, 0, 0]),
			eof(),
		]
		.join("\r\n");
		let img = parse_str(&text).unwrap();
		assert_eq!(img.base, 0x0801FFF0);
		assert_eq!(img.data.len(), 0x34);
		assert!(matches_hub(&text, &img));
	}

	#[test]
	fn hub_flatten_detects_cross_segment_gap() {
		let text = [
			rec(2, 0, 4, &[0x00, 0x01]),
			rec(16, 0xFFE0, 0, &[0x11; 16]),
			rec(2, 0, 4, &[0x00, 0x02]),
			rec(16, 0x0000, 0, &[0x22; 16]),
			eof(),
		]
		.join("\r\n");
		let img = parse_str(&text).unwrap();
		assert!(!matches_hub(&text, &img));
	}

	fn legacy_parse(text: &str) -> (u32, Vec<u8>) {
		let mut offset: u32 = 0;
		let mut records: Vec<(u32, Vec<u8>)> = Vec::new();
		for line in text.lines() {
			let Some(hex) = line.trim().strip_prefix(':') else {
				continue;
			};
			let bytes: Vec<u8> = (0..hex.len() / 2)
				.map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
				.collect();
			let len = bytes[0] as usize;
			let addr = ((bytes[1] as u32) << 8) | bytes[2] as u32;
			let data = &bytes[4..4 + len];
			match bytes[3] {
				0x00 => records.push((offset + addr, data.to_vec())),
				0x01 => break,
				0x02 => offset = (((data[0] as u32) << 8) | data[1] as u32) << 4,
				0x04 => offset = (((data[0] as u32) << 8) | data[1] as u32) << 16,
				_ => {}
			}
		}
		let base = records.iter().map(|(a, _)| *a).min().unwrap();
		let end = records
			.iter()
			.map(|(a, d)| *a + d.len() as u32)
			.max()
			.unwrap();
		let mut out = vec![0u8; (end - base) as usize];
		for (addr, data) in records {
			let i = (addr - base) as usize;
			out[i..i + data.len()].copy_from_slice(&data);
		}
		(base, out)
	}

	#[test]
	fn real_firmware_files() {
		let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/research/firmware"));
		let Ok(entries) = std::fs::read_dir(dir) else {
			return;
		};
		let mut n = 0;
		for e in entries.flatten() {
			let p = e.path();
			if p.extension().and_then(|x| x.to_str()) != Some("hex") {
				continue;
			}
			let text = std::fs::read_to_string(&p).unwrap();
			let img = parse_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
			let (base, data) = legacy_parse(&text);
			assert_eq!((img.base, &img.data), (base, &data), "{}", p.display());
			assert!(matches_hub(&text, &img), "{}", p.display());
			n += 1;
		}
		assert!(n == 0 || n == 49, "found {n} files");
	}
}
