mod channel;
mod commands;
mod descriptor;
mod image;
mod packets;
mod prepare;
mod upload;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand};

pub use commands::default_screen_name;
use commands::{clear_images, default_screen, mic, set_state, show, touch_link};
pub use descriptor::{parse_report_descriptor, read_descriptor, siblings, unique_paths};
use upload::upload;

pub(crate) use packets::{build_set_default, build_set_mic, build_set_state, build_set_touch_link};

#[cfg(feature = "gui")]
pub(crate) use commands::{
	delete_images, read_state, write_default, write_mic, write_state, write_touch_link, ScreenState,
};
#[cfg(feature = "gui")]
pub(crate) use prepare::{kind_for_model, ScreenKind};
#[cfg(feature = "gui")]
pub(crate) use upload::{load_images, send_images};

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
	#[command(
		about = "Upload images to the dongle screen (first file is the main image)",
		long_about = "Upload images to the dongle screen. The first file is the main image, the rest \
		are shown at random. BEAST X V2: PNG, JPEG or GIF of exactly 320x170, under 13 MB in total. \
		HUAN / HUAN M: 360x360 BMP or PPM (sent as RGB565), raw big-endian RGB565 files of \
		259200 bytes, or 224x224 GIF, under 650 KB in total. Images are not resized."
	)]
	Upload {
		#[arg(required = true)]
		files: Vec<PathBuf>,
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
		Some(ScreenAction::Upload { files, yes }) => upload(path, json, files, yes),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn cli_shapes() {
		use clap::Parser;
		let c = crate::cli::Cli::try_parse_from([
			"wl-mouse", "screen", "upload", "a.png", "b.gif", "-y",
		])
		.unwrap();
		match c.command {
			crate::cli::Commands::Screen(ScreenArgs {
				action: Some(ScreenAction::Upload { files, yes }),
			}) => {
				assert_eq!(files.len(), 2);
				assert!(yes);
			}
			_ => panic!(),
		}
		assert!(crate::cli::Cli::try_parse_from(["wl-mouse", "screen", "upload"]).is_err());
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
