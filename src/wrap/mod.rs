use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

#[cfg(test)]
mod fake;
mod fields;
mod focus;
mod mouse;
mod process;
mod request;
mod restore;
mod session;
mod signals;
mod state;

pub use process::read_stat;
pub use restore::run_restore;

use focus::run_focus;
use process::{exit_code, resolve_command};
use request::Request;
use session::{finish_and_exit, OpenFail, Session};
use signals::{spawn, Signals};

const WRAP_AFTER_HELP: &str = "\
Settings are written to the profile that is active when wrap starts (or to the profile an \
already running wrap for the same device uses). Switching profiles while the command runs \
does not move them.

The original values are saved to a state file in the runtime directory before anything is \
changed. On exit, Ctrl-C, SIGTERM or SIGHUP (forwarded to the command) the settings are \
restored and wrap exits with the command's exit code. If wrap itself is killed, the next \
wrap or `wl-mouse restore` puts the settings back. When several wraps run for the same \
device, the last one to exit restores. If the mouse is unreachable, the command runs \
without changing anything.";

#[derive(Args)]
#[command(after_help = WRAP_AFTER_HELP)]
pub struct WrapArgs {
	#[arg(
		short,
		long,
		help = "Polling rate in Hz (default when nothing else is given: highest supported)"
	)]
	pub rate: Option<u16>,
	#[arg(
		long,
		help = "DPI for every stage (X/Y ratio and stage count are kept)"
	)]
	pub dpi: Option<u16>,
	#[arg(long, help = "LOD value")]
	pub lod: Option<f32>,
	#[arg(long, help = "Debounce time in ms (0-15)")]
	pub debounce: Option<u8>,
	#[arg(long, help = "Enable high-speed mode while running")]
	pub high_speed: bool,
	#[arg(long, help = "Enable turbo mode while running (implies --high-speed)")]
	pub turbo: bool,
	#[arg(
		short,
		long,
		help = "Only apply settings while a window of the command (or its children) is focused (Hyprland)"
	)]
	pub focus: bool,
	#[arg(trailing_var_arg = true, required = true)]
	pub command: Vec<String>,
}

#[derive(Args)]
pub struct RestoreArgs {
	#[arg(
		long,
		value_name = "FILE",
		help = "Restore from this file (a wrap state file or an update-snapshot-<pid>.json)"
	)]
	pub snapshot: Option<PathBuf>,
	#[arg(
		long,
		help = "Restore even if the wrap that saved the state is still running"
	)]
	pub force: bool,
}

pub fn run(path: Option<&str>, _json: bool, args: WrapArgs) -> Result<()> {
	let req = Request::new(&args)?;
	resolve_command(&args.command)?;
	let signals = Signals::install()?;
	if args.focus {
		return run_focus(path, &req, &args.command, &signals);
	}
	let session = match Session::open(path, &req) {
		Ok(mut s) => match s.apply("Applied") {
			Ok(()) => Some(s),
			Err(e) => {
				crate::elog!(
					"Warning: could not apply settings ({e:#}); running {} without changes",
					args.command[0]
				);
				s.finish();
				None
			}
		},
		Err(OpenFail::Invalid(e)) => return Err(e),
		Err(OpenFail::Unavailable(e)) => {
			crate::elog!(
				"Warning: {e:#}; running {} without changing mouse settings",
				args.command[0]
			);
			None
		}
	};
	if let Some(s) = signals.received() {
		finish_and_exit(session, 128 + s);
	}
	let status = spawn(&args.command, &signals)?.wait()?;
	finish_and_exit(session, exit_code(status))
}
