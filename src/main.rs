#[macro_export]
macro_rules! out {
	($($t:tt)*) => {{
		use std::io::Write as _;
		let _ = writeln!(std::io::stdout(), $($t)*);
	}};
}

#[macro_export]
macro_rules! elog {
	($($t:tt)*) => {{
		use std::io::Write as _;
		let _ = writeln!(std::io::stderr(), $($t)*);
	}};
}

#[macro_export]
macro_rules! elog_inline {
	($($t:tt)*) => {{
		use std::io::Write as _;
		let mut e = std::io::stderr();
		let _ = write!(e, $($t)*);
		let _ = e.flush();
	}};
}

mod battery;
mod bootloader;
mod buttons;
mod cli;
mod commands;
mod consts;
mod demo;
mod device;
mod extras;
mod fwhash;
#[cfg(feature = "gui")]
mod gui;
mod hex;
#[cfg(unix)]
mod hyprland;
mod keys;
mod lock;
mod macros;
mod models;
mod protocol;
mod screen;
mod sensor;
mod types;
mod update;
mod watch;
mod wrap;

use anyhow::{bail, Result};
use clap::Parser;
use serde::Serialize;

use cli::{Cli, Commands};
use commands::*;

pub fn print_output<T: Serialize>(
	data: T,
	json: bool,
	plain_printer: impl FnOnce(T),
) -> Result<()> {
	if json {
		out!("{}", serde_json::to_string_pretty(&data)?);
	} else {
		plain_printer(data);
	}
	Ok(())
}

fn main() {
	let cli = Cli::parse();
	if let Err(e) = run(cli) {
		elog!("Error: {e:#}");
		std::process::exit(1);
	}
}

fn run(cli: Cli) -> Result<()> {
	let path = cli.device.as_deref();
	let json = cli.json;

	match cli.command {
		Commands::List => cmd_list(json),
		Commands::Info => cmd_info(path, json),
		Commands::Profile { id, action } => cmd_profile(path, id, action, json),
		Commands::Dpi { action } => cmd_dpi(path, action, json),
		Commands::PollingRate { rate } => cmd_polling_rate(path, rate, json),
		Commands::Lod { value, precise } => cmd_lod(path, value, precise, json),
		Commands::Debounce { ms } => cmd_debounce(path, ms, json),
		Commands::AngleSnap { value } => cmd_toggle(
			path,
			"Angle snap",
			"angle_snap",
			value,
			json,
			|d, p| d.angle_snap(p),
			|d, p, v| d.set_angle_snap(p, v),
		),
		Commands::MotionSync { value } => cmd_toggle(
			path,
			"Motion sync",
			"motion_sync",
			value,
			json,
			|d, p| d.motion_sync(p),
			|d, p, v| d.set_motion_sync(p, v),
		),
		Commands::AngleTune { value } => cmd_angle_tune(path, value, json),
		Commands::RippleControl { value } => cmd_toggle(
			path,
			"Ripple control",
			"ripple_control",
			value,
			json,
			|d, p| d.ripple_control(p),
			|d, p, v| d.set_ripple_control(p, v),
		),
		Commands::HighSpeed { value } => cmd_toggle(
			path,
			"High-speed mode",
			"high_speed",
			value,
			json,
			|d, p| d.hyper_mode(p),
			|d, p, v| {
				if !v {
					if d.turbo_mode(p).unwrap_or(false) {
						elog!("Turbo mode set to off (requires high-speed mode)");
					}
					let _ = d.set_turbo_mode(p, false);
				}
				d.set_hyper_mode(p, v)
			},
		),
		Commands::Turbo { value } => {
			cmd_toggle(
				path,
				"Turbo mode",
				"turbo",
				value,
				json,
				|d, p| d.turbo_mode(p),
				|d, p, v| {
					if v && !d.hyper_mode(p)? {
						bail!("turbo mode requires high-speed mode (run 'wl-mouse high-speed on' first)");
					}
					d.set_turbo_mode(p, v)
				},
			)
		}
		Commands::SleepTime { minutes } => cmd_sleep_time(path, minutes, json),
		Commands::Button(a) => buttons::run(path, json, a),
		Commands::Macro(a) => macros::run(path, json, a),
		Commands::Light(a) => extras::run_light(path, json, a),
		Commands::ButtonCombine(a) => extras::run_button_combine(path, json, a),
		Commands::Pair(a) => extras::run_pair(path, json, a),
		Commands::Bhop(a) => sensor::run_bhop(path, json, a),
		Commands::SensorPosition(a) => sensor::run_cog(path, json, a),
		Commands::DynamicDpi(a) => sensor::run_dynamic_dpi(path, json, a),
		Commands::Screen(a) => screen::run(path, json, a),
		Commands::Watch(a) => watch::run(path, json, a),
		#[cfg(feature = "gui")]
		Commands::Gui(a) => gui::run(path, json, a),
		Commands::Wrap(a) => wrap::run(path, json, a),
		Commands::Restore(a) => wrap::run_restore(path, json, a),
		Commands::Update(a) => update::cmd_update(path, json, a),
		Commands::Reset { yes } => cmd_reset(path, yes, json),
	}
}

pub fn confirm(prompt: &str) -> Result<bool> {
	elog_inline!("{prompt} [y/N] ");
	let mut line = String::new();
	std::io::stdin().read_line(&mut line)?;
	Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub fn parse_bool(s: &str) -> Result<bool> {
	match s.to_lowercase().as_str() {
		"on" | "true" | "1" | "yes" | "enable" => Ok(true),
		"off" | "false" | "0" | "no" | "disable" => Ok(false),
		_ => bail!("expected on/off, got '{s}'"),
	}
}
