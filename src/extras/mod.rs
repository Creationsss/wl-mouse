use std::time::Duration;

use anyhow::{bail, Result};

use crate::device::Device;
use crate::models::Model;

fn sleep_ms(ms: u64) {
	std::thread::sleep(Duration::from_millis(ms));
}

fn hex_rgb(c: [u8; 3]) -> String {
	format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_rgb(s: &str) -> Result<[u8; 3]> {
	let t = s.trim();
	let t = t.strip_prefix('#').unwrap_or(t);
	let t = t
		.strip_prefix("0x")
		.or_else(|| t.strip_prefix("0X"))
		.unwrap_or(t);
	if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
		bail!("invalid colour '{s}' (expected RRGGBB, e.g. ff8800)");
	}
	let v = u32::from_str_radix(t, 16)?;
	Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn open_mouse(path: Option<&str>) -> Result<Device> {
	let dev = Device::open(path)?;
	dev.require_mouse()?;
	Ok(dev)
}

fn gate(dev: &Device, flag: fn(&Model) -> bool, what: &str, force: bool) -> Result<()> {
	match dev.model() {
		None => {
			crate::elog!("Warning: unknown model; {what} may not be supported");
			Ok(())
		}
		Some(m) if flag(m) => Ok(()),
		Some(m) if force => {
			crate::elog!(
				"Warning: {what} is not enabled for {} in the hub; continuing because of --force",
				m.model_en
			);
			Ok(())
		}
		Some(m) => bail!("{what} is not available on {}", m.model_en),
	}
}

fn new_protocol(dev: &Device) -> bool {
	dev.model().is_none_or(|m| m.is_new_protocol.trim() != "0")
}

mod colors;
mod dpi;
mod light;
mod pair;
mod profile;
mod toggle;

pub use colors::*;
pub use dpi::*;
pub use light::*;
pub use pair::*;
pub use profile::*;
pub use toggle::*;

#[cfg(test)]
mod test_util {
	use crate::consts::REPORT_SIZE;
	use crate::protocol::Buf;

	pub(super) fn resp(h: u8, bytes: &[(usize, u8)]) -> Buf {
		let mut r = [0u8; REPORT_SIZE];
		for &(k, v) in bytes {
			r[k - h as usize] = v;
		}
		r
	}
}
