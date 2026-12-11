mod channel;
mod commands;
mod descriptor;
mod packets;
mod prepare;

use anyhow::Result;
use clap::{Args, Subcommand};

pub use commands::default_screen_name;
use commands::{clear_images, default_screen, mic, set_state, show, touch_link};
pub use descriptor::{parse_report_descriptor, read_descriptor, siblings, unique_paths};

pub(crate) use packets::{build_set_default, build_set_mic, build_set_state, build_set_touch_link};

#[derive(Args)]
pub struct ScreenArgs {
	#[command(subcommand)]
	pub action: Option<ScreenAction>,
}

#[derive(Subcommand)]
pub enum ScreenAction {
	#[command(about = "Turn the dongle screen on")]
	On,
	#[command(about = "Turn the dongle screen off")]
	Off,
	#[command(
		about = "Get or set the default screen (BEAST X V2: mouse, usb, media; HUAN: on/off parameter display)"
	)]
	Default { value: Option<String> },
	#[command(about = "Get or set touch double-tap link (BEAST X V2)")]
	TouchLink { value: Option<String> },
	#[command(about = "Get or set the dongle microphone (HUAN, HUAN M)")]
	Mic { value: Option<String> },
	#[command(about = "Delete all user images from the dongle")]
	ClearImages {
		#[arg(short, long, help = "Skip the confirmation prompt")]
		yes: bool,
	},
}

pub fn run(path: Option<&str>, json: bool, args: ScreenArgs) -> Result<()> {
	match args.action {
		None => show(path, json),
		Some(ScreenAction::On) => set_state(path, json, true),
		Some(ScreenAction::Off) => set_state(path, json, false),
		Some(ScreenAction::Default { value }) => default_screen(path, json, value),
		Some(ScreenAction::TouchLink { value }) => touch_link(path, json, value),
		Some(ScreenAction::Mic { value }) => mic(path, json, value),
		Some(ScreenAction::ClearImages { yes }) => clear_images(path, json, yes),
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn cli_shapes() {
		use clap::Parser;
		assert!(
			crate::cli::Cli::try_parse_from(["wl-mouse", "screen", "default", "media"]).is_ok()
		);
		assert!(
			crate::cli::Cli::try_parse_from(["wl-mouse", "screen", "touch-link", "on"]).is_ok()
		);
		assert!(
			crate::cli::Cli::try_parse_from(["wl-mouse", "screen", "clear-images", "-y"]).is_ok()
		);
	}
}
