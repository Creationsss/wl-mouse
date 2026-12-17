mod commands;
mod events;
mod packets;
mod tokens;

use clap::{Args, Subcommand};

pub(crate) use commands::encode_tokens;
#[cfg(feature = "gui")]
pub(crate) use commands::{
	check_name, delete_macro, list_slots, macro_stats, read_macro, rename_macro, save_macro,
	supports_macros,
};
pub use commands::{macro_size, run};

#[derive(Args)]
pub struct MacroArgs {
	#[command(subcommand)]
	action: Option<MacroAction>,
}

#[derive(Subcommand)]
enum MacroAction {
	#[command(about = "List the four macro slots (default)")]
	List,

	#[command(about = "Show a macro as event tokens")]
	Show {
		#[arg(help = "Macro slot (1-4)")]
		id: u16,
	},

	#[command(about = "Delete a macro and unbind buttons that use it")]
	Delete {
		#[arg(help = "Macro slot (1-4)")]
		id: u16,
		#[arg(short, long, help = "Skip confirmation")]
		yes: bool,
	},

	#[command(about = "Rename a macro")]
	Rename {
		#[arg(help = "Macro slot (1-4)")]
		id: u16,
		#[arg(help = "New name (up to 25 characters, GBK encodable)")]
		name: String,
	},

	#[command(
		about = "Write a macro",
		after_help = "EVENT tokens:\n  +a / -a              key down / key up (a-z, 0-9, f1-f24, enter, esc, space, minus, kp1, 0xNN, ...)\n  \
		+lctrl / -lctrl      modifier down / up (lctrl lshift lalt lwin rctrl rshift ralt rwin)\n  \
		+mouse:left / -mouse:left   mouse button down / up (left right middle back forward)\n  \
		wheel:up / wheel:down        one wheel notch\n  \
		50ms / 2s            delay\n  \
		press:<key|modifier|mouse:btn>   down immediately followed by up\n  \
		down:<x> / up:<x>    same as +<x> / -<x>\n\n\
		Put `--` before the events if the first one starts with '-'.\n\
		Example: wl-mouse macro set 1 --name Copy +lctrl 10ms +c 10ms -c -lctrl"
	)]
	Set {
		#[arg(help = "Macro slot (1-4)")]
		id: u16,
		#[arg(
			short,
			long,
			help = "Macro name (default: keep current, or \"Macro N\")"
		)]
		name: Option<String>,
		#[arg(
			required = true,
			num_args = 1..,
			allow_hyphen_values = true,
			trailing_var_arg = true,
			value_name = "EVENT",
			help = "Event tokens (see below)"
		)]
		events: Vec<String>,
	},
}

#[cfg(test)]
mod tests {
	use super::*;

	fn cli_events(args: &[&str]) -> Option<(u16, Option<String>, Vec<String>)> {
		use clap::Parser;
		let mut full = vec!["wl-mouse", "macro", "set"];
		full.extend_from_slice(args);
		let cli = crate::cli::Cli::try_parse_from(full).ok()?;
		match cli.command {
			crate::cli::Commands::Macro(MacroArgs {
				action: Some(MacroAction::Set { id, name, events }),
			}) => Some((id, name, events)),
			_ => None,
		}
	}

	#[test]
	fn cli_accepts_hyphen_events() {
		let (id, name, ev) =
			cli_events(&["2", "--name", "Copy", "+lctrl", "-c", "-h", "-lctrl"]).unwrap();
		assert_eq!((id, name.as_deref()), (2, Some("Copy")));
		assert_eq!(ev, vec!["+lctrl", "-c", "-h", "-lctrl"]);
		let (_, _, ev) = cli_events(&["1", "--", "-a", "+a"]).unwrap();
		assert_eq!(ev, vec!["-a", "+a"]);
		let (_, name, ev) = cli_events(&["1", "+a", "-a", "50ms"]).unwrap();
		assert_eq!(name, None);
		assert_eq!(ev, vec!["+a", "-a", "50ms"]);
		assert!(cli_events(&["1"]).is_none());
	}
}
