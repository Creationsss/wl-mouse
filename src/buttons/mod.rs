mod action;
mod action_text;
#[cfg(feature = "gui")]
pub(crate) mod api;
mod btn;
mod commands;
#[cfg(feature = "gui")]
mod describe;
mod dongle;
mod packets;

use anyhow::{bail, Result};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::device::Device;

use action::Action;
use btn::{Btn, DONGLE_BUTTONS, MOUSE_BUTTONS};
use commands::{apply, parse_target, validate_action};
pub use dongle::reset_macro_bindings;
use dongle::{buttons_for, read_button, write_button};

#[derive(Args)]
pub struct ButtonArgs {
	#[arg(
		short,
		long,
		global = true,
		help = "Profile to read or change (default: active profile)"
	)]
	profile: Option<u8>,

	#[arg(
		long,
		global = true,
		help = "Also expose the DPI button (index 20) and raw:<type>:<hex> actions"
	)]
	advanced: bool,

	#[command(subcommand)]
	action: Option<ButtonAction>,
}

#[derive(Subcommand)]
enum ButtonAction {
	#[command(about = "List button mappings (default)")]
	List,

	#[command(
		about = "Remap a button",
		after_help = "ACTION: left|right|middle|back|forward|button6|button7|button8|scroll-up|scroll-down|\n\
		disable|double-click|dpi-up|dpi-down|dpi-cycle|dpi-cycle-down|dpi-lock:<dpi>[x<dpi_y>]|\n\
		profile-up|profile-down|profile-cycle|profile-cycle-down|polling-cycle|lod-cycle|\n\
		media:<play-pause|next|prev|stop|mute|volume-up|volume-down|media-player|mail|calculator|\n\
		my-computer|browser|www-home|www-refresh|lighting-up|lighting-down|eject|copy|cut|paste|0xNNNN>|\n\
		key:[ctrl+][shift+][alt+][win+][rctrl+][rshift+][ralt+][rwin+]<key>|\n\
		macro:<1-4>[:times=N|:hold|:toggle]\n\n\
		Examples:\n  wl-mouse button set back key:ctrl+c\n  wl-mouse button set forward media:volume-up -p 2\n  wl-mouse button set middle macro:1:times=3"
	)]
	Set {
		#[arg(
			help = "Button: left|right|middle|back|forward|dongle-top|dongle-middle|dongle-bottom (dpi with --advanced)"
		)]
		button: String,
		#[arg(help = "Action to assign (see below)")]
		action: String,
		#[arg(
			long,
			help = "Skip the safety checks (left click kept, macro not empty)"
		)]
		force: bool,
	},

	#[command(about = "Restore default mappings")]
	Reset {
		#[arg(help = "Button to reset")]
		button: Option<String>,
		#[arg(long, help = "Reset every button", conflicts_with = "button")]
		all: bool,
		#[arg(long, help = "Skip the left-click safety check")]
		force: bool,
	},
}

pub(crate) fn default_binding_packets(
	profile: u8,
	dongle_id: Option<u8>,
) -> Vec<crate::protocol::Buf> {
	let mouse = MOUSE_BUTTONS
		.iter()
		.chain(&[Btn::Dpi])
		.map(|b| (*b, packets::MOUSE_DEVICE_ID));
	let dongle = dongle_id
		.into_iter()
		.flat_map(|id| DONGLE_BUTTONS.iter().map(move |b| (*b, id)));
	mouse
		.chain(dongle)
		.map(|(b, id)| {
			let (kind, data) = b.default_action().encode();
			packets::build_set_button(id, profile, b.index(), kind, &data)
		})
		.collect()
}

#[derive(Serialize)]
struct RawMapping {
	#[serde(rename = "type")]
	kind: u8,
	data: Vec<u8>,
}

#[derive(Serialize)]
struct Mapping {
	button: &'static str,
	#[serde(rename = "type")]
	kind: &'static str,
	action: String,
	raw: RawMapping,
}

impl Mapping {
	fn new(btn: Btn, action: &Action) -> Self {
		let (kind, data) = action.encode();
		Mapping {
			button: btn.name(),
			kind: action.type_name(),
			action: action.to_string(),
			raw: RawMapping { kind, data },
		}
	}
}

#[derive(Serialize)]
struct SetResult {
	profile: u8,
	#[serde(flatten)]
	mapping: Mapping,
}

pub fn run(path: Option<&str>, json: bool, args: ButtonArgs) -> Result<()> {
	let advanced = args.advanced;
	match args.action.unwrap_or(ButtonAction::List) {
		ButtonAction::List => {
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let profile = dev.resolve_profile(args.profile)?;
			let mut list = Vec::new();
			for (btn, device_id) in buttons_for(&dev, advanced) {
				let action = read_button(&dev, device_id, profile, btn)?;
				list.push(Mapping::new(btn, &action));
			}
			if !list
				.iter()
				.any(|m| m.raw.kind == 1 && m.raw.data == [1] && !m.button.starts_with("dongle"))
			{
				crate::elog!("Warning: no mouse button is mapped to left click");
			}
			crate::print_output(list, json, |items| {
				crate::out!("Profile {profile} buttons:");
				for m in items {
					crate::out!("  {:<14} {}", m.button, m.action);
				}
			})
		}
		ButtonAction::Set {
			button,
			action,
			force,
		} => {
			let btn = parse_target(&button, advanced)?;
			let action = Action::parse(&action)?;
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let profile = dev.resolve_profile(args.profile)?;
			validate_action(&dev, &action, advanced, force)?;
			let mapping = apply(&dev, profile, btn, &action, force)?;
			crate::print_output(SetResult { profile, mapping }, json, |r| {
				crate::out!(
					"Profile {}: {} -> {}",
					r.profile,
					r.mapping.button,
					r.mapping.action
				);
			})
		}
		ButtonAction::Reset { button, all, force } => {
			if button.is_none() && !all {
				bail!("specify a button or --all");
			}
			let target = button
				.as_deref()
				.map(|b| parse_target(b, advanced))
				.transpose()?;
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let profile = dev.resolve_profile(args.profile)?;
			let mut done = Vec::new();
			match target {
				Some(btn) => {
					done.push(apply(&dev, profile, btn, &btn.default_action(), force)?);
				}
				None => {
					for (btn, device_id) in buttons_for(&dev, advanced) {
						let action = btn.default_action();
						write_button(&dev, device_id, profile, btn, &action)?;
						let after = read_button(&dev, device_id, profile, btn)?;
						if after != action {
							bail!("{} reads back as '{after}' after reset", btn.name());
						}
						done.push(Mapping::new(btn, &after));
					}
				}
			}
			crate::print_output(done, json, |items| {
				for m in items {
					crate::out!("Profile {profile}: {} reset to {}", m.button, m.action);
				}
			})
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn cli_button(args: &[&str]) -> Option<ButtonArgs> {
		use clap::Parser;
		let mut full = vec!["wl-mouse", "button"];
		full.extend_from_slice(args);
		match crate::cli::Cli::try_parse_from(full).ok()?.command {
			crate::cli::Commands::Button(a) => Some(a),
			_ => None,
		}
	}

	#[test]
	fn cli_parsing() {
		let a = cli_button(&["set", "back", "key:ctrl+c", "-p", "2", "--force"]).unwrap();
		assert_eq!(a.profile, Some(2));
		assert!(matches!(
			a.action,
			Some(ButtonAction::Set { ref button, ref action, force: true }) if button == "back" && action == "key:ctrl+c"
		));
		let a = cli_button(&["-p", "3", "reset", "--all"]).unwrap();
		assert_eq!(a.profile, Some(3));
		assert!(matches!(
			a.action,
			Some(ButtonAction::Reset {
				button: None,
				all: true,
				..
			})
		));
		assert!(cli_button(&["reset", "left", "--all"]).is_none());
		let a = cli_button(&["--advanced"]).unwrap();
		assert!(a.advanced && a.action.is_none());
	}
}
