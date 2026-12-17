mod cmd;
mod detect;
mod download;
mod flash;
mod plan;
mod target;
mod version;

use std::time::Duration;

pub use cmd::cmd_update;
#[cfg(feature = "gui")]
pub(crate) use detect::{installed_versions, Installed};
pub use download::{encode_segment, FwFile};
#[cfg(feature = "gui")]
pub(crate) use plan::{plan_only, PlanData};
pub use target::{find_target, Kind, Target};
pub use version::{decide, needs_update, oldest, version_from_filename, Decision};

const MAX_DOWNLOAD: u64 = 16 * 1024 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(120);
const BEAST_G_WARN_BELOW: &str = "0.0.2.17";
const LCD512_DEVICE_ID: u8 = 3;

#[derive(clap::Args)]
pub struct UpdateArgs {
	#[arg(
		long,
		help = "Reflash even if the firmware is already up to date (also needed to downgrade)"
	)]
	pub force: bool,
	#[arg(
		short,
		long,
		help = "Skip confirmation prompts (downgrades still ask unless --allow-downgrade)"
	)]
	pub yes: bool,
	#[arg(
		long,
		help = "Allow installing older firmware without the extra confirmation (needs --force)"
	)]
	pub allow_downgrade: bool,
	#[arg(
		long,
		help = "Flash firmware files whose SHA-256 is not in the built-in list of known files"
	)]
	pub allow_unknown_firmware: bool,
	#[arg(
		long,
		help = "Download, verify and parse the firmware and print the plan without flashing"
	)]
	pub dry_run: bool,
	#[arg(
		long = "experimental-512",
		help = "Allow the untested BEAST X V2 dongle display-MCU update over the 512-byte HID channel"
	)]
	pub experimental_512: bool,
}
