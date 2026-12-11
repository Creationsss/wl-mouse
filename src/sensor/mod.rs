mod bhop;

use anyhow::{bail, Result};

use crate::device::Device;

pub use bhop::{run_bhop, BhopArgs};

pub(crate) use bhop::build_set_bhop;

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

	#[test]
	fn bhop_validation() {
		assert_eq!(parse_bhop_dir("Down").unwrap(), 3);
		assert!(parse_bhop_dir("left").is_err());
		assert!(check_bhop_window(1000).is_ok());
		assert!(check_bhop_window(1010).is_err());
		assert!(check_bhop_window(15).is_err());
	}

	fn parse(args: &[&str]) -> crate::cli::Commands {
		use clap::Parser;
		crate::cli::Cli::try_parse_from(args).unwrap().command
	}

	#[test]
	fn cli_shapes() {
		match parse(&["wl-mouse", "bhop", "up", "--window", "250"]) {
			crate::cli::Commands::Bhop(a) => {
				assert_eq!((a.mode.as_deref(), a.window), (Some("up"), Some(250)));
			}
			_ => panic!(),
		}
	}
}
