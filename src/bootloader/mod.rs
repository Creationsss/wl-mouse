mod channel512;
mod channel64;
mod descriptor;
mod discovery;
mod packets;
mod packets512;
mod wait;

use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::consts::*;

pub use channel512::*;
pub use channel64::*;
pub use descriptor::*;
pub use discovery::*;
pub use packets::*;
pub use packets512::*;
pub use wait::*;

pub type Pkt = [u8; REPORT_SIZE];
pub const FEATURE512: usize = 512;
pub type Pkt512 = [u8; FEATURE512];

pub const PROGRAM_CHUNK: usize = 32;
pub const PROGRAM512_CHUNK: usize = 496;
pub const BL_CMD_PROGRAM512: u8 = 0x0D;
pub const BL_CMD_VERIFY512: u8 = 0x8E;
pub const BL_STATUS_HARD_FAIL: u8 = 0x05;
pub const APP_CMD_VERSION: u8 = 0x81;
pub const PACKET_ATTEMPTS: u32 = 5;
pub const REREADS: u32 = 30;
pub const ERASE_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_CACHE: i32 = 4096;

const HID_IO_RETRIES: u32 = 3;

pub fn sleep_ms(ms: u64) {
	std::thread::sleep(Duration::from_millis(ms));
}

pub fn sleep_us(us: u64) {
	if us == 0 {
		return;
	}
	let deadline = Instant::now() + Duration::from_micros(us);
	if us >= 1000 {
		std::thread::sleep(Duration::from_millis(us / 1000));
	}
	while Instant::now() < deadline {
		std::hint::spin_loop();
	}
}

pub fn progress(label: &str, done: usize, total: usize) {
	if total == 0 {
		return;
	}
	if done == 1 || done == total || done.is_multiple_of(64) {
		crate::elog_inline!("\r{label}: {}%", done * 100 / total);
	}
	if done == total {
		crate::elog!();
	}
}

pub fn chunk_addr(base: u32, index: usize, size: usize) -> Result<u32> {
	u32::try_from(index * size)
		.ok()
		.and_then(|off| base.checked_add(off))
		.context("firmware address overflow")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn chunk_addresses() {
		assert_eq!(chunk_addr(0x7000, 2, 32).unwrap(), 0x7040);
		assert!(chunk_addr(u32::MAX - 10, 1, 32).is_err());
	}

	#[test]
	fn sleep_us_waits() {
		let t = Instant::now();
		sleep_us(1500);
		assert!(t.elapsed() >= Duration::from_micros(1500));
		let t = Instant::now();
		sleep_us(300);
		assert!(t.elapsed() >= Duration::from_micros(300));
	}
}
