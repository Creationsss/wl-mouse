use std::time::Duration;

use crate::consts::*;

pub type Buf = [u8; REPORT_SIZE];

pub const STATUS_OK: u8 = 0xA1;
pub const STATUS_OK2: u8 = 0x02;
pub const STATUS_PENDING: u8 = 0xA0;
pub const STATUS_UNSUPPORTED: u8 = 0xA2;

const COMMON_DELAY_MS: u64 = 30;
const MAX_SENDS: u32 = 5;
const HID_IO_RETRIES: u32 = 3;

fn sleep_ms(ms: u64) {
	std::thread::sleep(Duration::from_millis(ms));
}

pub fn first_read_delay(data: &Buf) -> u64 {
	match (data[4], data[5]) {
		(0x00, 0x81) => 200,
		(0x00, 0x82) | (0x00, 0x83) => 100,
		(0x01, 0x81) | (0x02, 0x81) => 100,
		_ => COMMON_DELAY_MS,
	}
}

pub fn is_ok(status: u8) -> bool {
	status == STATUS_OK || status == STATUS_OK2
}

mod packets;
mod transport;

pub use packets::*;
pub use transport::*;

#[cfg(test)]
mod tests;
