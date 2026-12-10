use anyhow::{bail, Result};

use crate::device::Device;
#[cfg(unix)]
use crate::hyprland;

#[allow(clippy::too_many_arguments)]
pub(crate) fn cmd_wrap(
	path: Option<&str>,
	rate: Option<u16>,
	dpi: Option<u16>,
	lod: Option<f32>,
	debounce: Option<u8>,
	high_speed: bool,
	turbo: bool,
	focus: bool,
	command: &[String],
) -> Result<()> {
	let high_speed = high_speed || turbo;
	let rate = rate.or(
		if dpi.is_none() && lod.is_none() && debounce.is_none() && !high_speed {
			Some(8000)
		} else {
			None
		},
	);

	if let Some(r) = rate {
		if !matches!(r, 125 | 250 | 500 | 1000 | 2000 | 4000 | 8000) {
			bail!("invalid polling rate: {r} (valid: 125/250/500/1000/2000/4000/8000)");
		}
	}
	if let Some(v) = lod {
		let valid = [0.7_f32, 1.0, 2.0];
		if !valid.iter().any(|&x| (x - v).abs() < 0.01) {
			bail!("invalid LOD: {v} (valid: 0.7, 1, 2)");
		}
	}

	let dev = Device::open(path)?;
	let profile = dev.active_profile()?;

	let orig_rate = rate.map(|_| dev.polling_rate(profile)).transpose()?;
	let orig_dpi = dpi.map(|_| dev.dpi_stages(profile)).transpose()?;
	let orig_lod = lod.map(|_| dev.lod(profile)).transpose()?;
	let orig_debounce = debounce.map(|_| dev.debounce(profile)).transpose()?;
	let orig_high_speed = high_speed.then(|| dev.hyper_mode(profile)).transpose()?;
	let orig_turbo = turbo.then(|| dev.turbo_mode(profile)).transpose()?;

	let apply = |label: &str| -> Result<bool> {
		let mut changed = false;
		if let (Some(r), Some(orig)) = (rate, orig_rate) {
			if orig != r {
				dev.set_polling_rate(profile, r)?;
				eprintln!("{label}: Polling rate: {orig} -> {r} Hz");
				changed = true;
			}
		}
		if let (Some(d), Some((active, ref stages))) = (dpi, &orig_dpi) {
			let current = stages
				.get((*active as usize).wrapping_sub(1))
				.map(|s| s.0)
				.unwrap_or(0);
			if current != d {
				let new_stages: Vec<(u16, u16)> = stages.iter().map(|_| (d, d)).collect();
				dev.set_dpi_stages(profile, &new_stages)?;
				eprintln!("{label}: DPI: {current} -> {d}");
				changed = true;
			}
		}
		if let (Some(v), Some(orig)) = (lod, orig_lod) {
			if (orig.0 - v).abs() > 0.01 {
				dev.set_lod(profile, v, dev.check_lod(v, false)?)?;
				eprintln!("{label}: LOD: {}mm -> {v}mm", orig.0);
				changed = true;
			}
		}
		if let (Some(d), Some(orig)) = (debounce, orig_debounce) {
			if orig != d {
				dev.set_debounce(profile, d)?;
				eprintln!("{label}: Debounce: {orig}ms -> {d}ms");
				changed = true;
			}
		}
		if orig_high_speed == Some(false) {
			dev.set_hyper_mode(profile, true)?;
			eprintln!("{label}: High-speed mode: off -> on");
			changed = true;
		}
		if orig_turbo == Some(false) {
			dev.set_turbo_mode(profile, true)?;
			eprintln!("{label}: Turbo mode: off -> on");
			changed = true;
		}
		Ok(changed)
	};

	let restore = |label: &str| -> Result<()> {
		if orig_turbo == Some(false) {
			dev.set_turbo_mode(profile, false)?;
			eprintln!("{label}: Turbo mode restored: off");
		}
		if orig_high_speed == Some(false) {
			dev.set_hyper_mode(profile, false)?;
			eprintln!("{label}: High-speed mode restored: off");
		}
		if let (Some(orig), Some(r)) = (orig_rate, rate) {
			if orig != r {
				dev.set_polling_rate(profile, orig)?;
				eprintln!("{label}: Polling rate restored: {orig} Hz");
			}
		}
		if let (Some(d), Some((active, ref stages))) = (dpi, &orig_dpi) {
			let current = stages
				.get((*active as usize).wrapping_sub(1))
				.map(|s| s.0)
				.unwrap_or(0);
			if current != d {
				dev.set_dpi_stages(profile, stages)?;
				eprintln!("{label}: DPI stages restored");
			}
		}
		if let (Some(orig), Some(v)) = (orig_lod, lod) {
			if (orig.0 - v).abs() > 0.01 {
				dev.set_lod(profile, orig.0, orig.1)?;
				eprintln!("{label}: LOD restored: {}mm", orig.0);
			}
		}
		if let (Some(orig), Some(d)) = (orig_debounce, debounce) {
			if orig != d {
				dev.set_debounce(profile, orig)?;
				eprintln!("{label}: Debounce restored: {orig}ms");
			}
		}
		Ok(())
	};

	if focus {
		#[cfg(not(unix))]
		bail!("--focus requires Unix (Hyprland is not available on this platform)");

		#[cfg(unix)]
		{
			let mut child = std::process::Command::new(&command[0])
				.args(&command[1..])
				.spawn()?;

			let child_pid = child.id();
			eprintln!("Waiting for window (PID {child_pid})...");

			let window_addr = {
				let mut addr = None;
				for _ in 0..50 {
					std::thread::sleep(std::time::Duration::from_millis(200));
					if let Some(status) = child.try_wait()? {
						std::process::exit(status.code().unwrap_or(1));
					}
					match hyprland::find_window_by_pid(child_pid) {
						Ok(a) => {
							addr = Some(a);
							break;
						}
						Err(_) => continue,
					}
				}
				addr.ok_or_else(|| anyhow::anyhow!("timed out waiting for window to appear"))?
			};

			eprintln!("Tracking window {window_addr}, settings apply on focus");
			let mut monitor = hyprland::FocusMonitor::new(window_addr)?;

			loop {
				if let Some(status) = child.try_wait()? {
					if monitor.focused {
						restore("Exit")?;
					}
					std::process::exit(status.code().unwrap_or(1));
				}

				if let Some(focused) = monitor.poll() {
					if focused {
						apply("Focused")?;
					} else {
						restore("Unfocused")?;
					}
				}
			}
		}
	} else {
		apply("Applied")?;

		let status = std::process::Command::new(&command[0])
			.args(&command[1..])
			.status();

		restore("Restored")?;

		let code = status?.code().unwrap_or(1);
		std::process::exit(code);
	}
}
