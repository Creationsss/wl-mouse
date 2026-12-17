mod bhop;
mod cog;
mod dynamic_dpi;

use anyhow::{bail, Result};

use crate::device::Device;

pub use bhop::{run_bhop, BhopArgs};
pub use cog::{run_cog, CogArgs};
pub use dynamic_dpi::{run_dynamic_dpi, DynamicDpiArgs};

pub(crate) use bhop::build_set_bhop;
pub(crate) use cog::build_set_cog;
pub(crate) use dynamic_dpi::build_set_adaptive;

#[cfg(feature = "gui")]
pub(crate) use bhop::{
	check_bhop_window, read_bhop, write_bhop, BHOP_WINDOW_DEFAULT, BHOP_WINDOW_MAX,
	BHOP_WINDOW_STEP,
};
#[cfg(feature = "gui")]
pub(crate) use cog::{check_cog, read_cog, write_cog, COG_RANGE};
#[cfg(feature = "gui")]
pub(crate) use dynamic_dpi::{
	check_points, read_dynamic, read_preview, write_dynamic, write_preview, ADAPTIVE_MAX_POINTS,
	ADAPTIVE_RATIO_MAX, ADAPTIVE_RATIO_MIN, ADAPTIVE_RESET, ADAPTIVE_SPEED_MAX,
};

pub(super) const DEV: u8 = 0x02;

pub(super) fn require_flag(
	dev: &Device,
	flag: impl Fn(&crate::models::Model) -> bool,
	what: &str,
) -> Result<()> {
	match dev.model() {
		Some(m) if !flag(m) => bail!("{what} is not supported on {}", m.model_en),
		Some(_) => Ok(()),
		None => {
			crate::elog!("Warning: unknown model, {what} may not be supported");
			Ok(())
		}
	}
}

pub(super) fn open_sensor(
	path: Option<&str>,
	profile: Option<u8>,
	what: &str,
) -> Result<(Device, u8)> {
	let dev = Device::open(path)?;
	require_flag(&dev, |m| m.sensor_perf(), what)?;
	dev.require_mouse()?;
	let profile = dev.resolve_profile(profile)?;
	Ok((dev, profile))
}

#[cfg(test)]
fn resp(pairs: &[(usize, u8)]) -> crate::protocol::Buf {
	let mut r = [0u8; 64];
	r[0] = 0xA1;
	for &(k, v) in pairs {
		r[k - 1] = v;
	}
	r
}

#[cfg(test)]
mod tests {
	use super::bhop::{check_bhop_window, parse_bhop_dir};
	use super::cog::check_cog;

	#[test]
	fn bhop_validation() {
		assert_eq!(parse_bhop_dir("Down").unwrap(), 3);
		assert!(parse_bhop_dir("left").is_err());
		assert!(check_bhop_window(1000).is_ok());
		assert!(check_bhop_window(1010).is_err());
		assert!(check_bhop_window(15).is_err());
		assert!(check_cog(-5, "x").is_ok());
		assert!(check_cog(6, "x").is_err());
	}

	fn parse(args: &[&str]) -> crate::cli::Commands {
		use clap::Parser;
		crate::cli::Cli::try_parse_from(args).unwrap().command
	}

	#[test]
	fn cli_shapes() {
		match parse(&[
			"wl-mouse",
			"sensor-position",
			"--x",
			"-3",
			"-y",
			"-5",
			"-p",
			"2",
		]) {
			crate::cli::Commands::SensorPosition(a) => {
				assert_eq!((a.x, a.y, a.profile), (Some(-3), Some(-5), Some(2)));
			}
			_ => panic!(),
		}
		match parse(&["wl-mouse", "bhop", "up", "--window", "250"]) {
			crate::cli::Commands::Bhop(a) => {
				assert_eq!((a.mode.as_deref(), a.window), (Some("up"), Some(250)));
			}
			_ => panic!(),
		}
		match parse(&[
			"wl-mouse",
			"dynamic-dpi",
			"on",
			"--point",
			"0:1",
			"--point",
			"20:1.5",
		]) {
			crate::cli::Commands::DynamicDpi(a) => {
				assert_eq!(a.state.as_deref(), Some("on"));
				assert_eq!(a.points, vec!["0:1", "20:1.5"]);
			}
			_ => panic!(),
		}
		match parse(&["wl-mouse", "dynamic-dpi", "preview", "off"]) {
			crate::cli::Commands::DynamicDpi(a) => {
				assert_eq!(
					(a.state.as_deref(), a.value.as_deref()),
					(Some("preview"), Some("off"))
				);
			}
			_ => panic!(),
		}
	}
}
