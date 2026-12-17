use std::sync::{Arc, Mutex};

use super::*;
use crate::device::{Device, ProfileSnapshot, Snapshot};
use crate::extras::{
	build_get_profile_name, build_reset_profile, build_set_dpi_colors, build_set_profile_name,
	build_toggle_get, build_toggle_set, device_light_target, encode_profile_name, get_toggle,
	parse_toggle, read_dpi_colors, read_light, read_profile_name, set_dpi_xy, set_toggle,
	write_light, COMBINE, DPI_INDICATOR, DPI_XY,
};
use crate::protocol::*;

fn device(hint: &str) -> Device {
	let cfg = DemoConfig::parse(hint).unwrap();
	let sim = Arc::new(Mutex::new(DemoMouse::new(&cfg).without_latency()));
	Device::from_backend(Backend::Demo(sim), cfg.entry()).unwrap()
}

#[test]
fn hint_parsing() {
	let c = DemoConfig::parse("1").unwrap();
	assert_eq!(
		(c.model.model_en.as_str(), c.conn, c.pid),
		("BEAST X V2", Conn::Dongle8k, 0xA856)
	);
	let c = DemoConfig::parse("").unwrap();
	assert_eq!(c.model.model_en, "BEAST X V2");
	let c = DemoConfig::parse(":wired").unwrap();
	assert_eq!((c.conn, c.pid), (Conn::Wired, 0xA857));
	let c = DemoConfig::parse("mini pro").unwrap();
	assert_eq!(
		(c.model.model_en.as_str(), c.pid),
		("BEAST MINI PRO", 0xA868)
	);
	let c = DemoConfig::parse("MINI PRO:wired").unwrap();
	assert_eq!((c.conn, c.pid), (Conn::Wired, 0xA869));
	assert_eq!(DemoConfig::parse("HUAN").unwrap().model.model_en, "HUAN");
	assert_eq!(
		DemoConfig::parse("HUAN M").unwrap().model.model_en,
		"HUAN M"
	);
	assert_eq!(
		DemoConfig::parse("MINI").unwrap().model.model_en,
		"BEAST MINI"
	);
	assert_eq!(
		DemoConfig::parse("no such mouse").unwrap().model.model_en,
		"BEAST X V2"
	);
	let e = DemoConfig::parse("1").unwrap().entry();
	assert_eq!((e.path.as_str(), e.vid, e.pid), (DEMO_PATH, WL_VID, 0xA856));
}

#[test]
fn open_resolves_model_and_link() {
	let dev = device("HUAN M");
	assert!(dev.is_demo());
	assert_eq!(dev.model().unwrap().model_en, "HUAN M");
	assert_eq!(dev.conn(), Some(Conn::Dongle8k));
	assert_eq!(dev.name, "HUAN M (8K dongle)");
	assert_eq!(dev.h(), 1);
	assert!(dev.mouse_online);
	assert!(dev.require_mouse().is_ok());
	let (vid, pid) = parse_paired_pid(&dev.query(&build_get_paired_pid()).unwrap(), dev.h());
	assert_eq!((vid, pid), (WL_VID, 0xA859));
	let wired = device("BEAST X:wired");
	assert!(wired.is_wired());
	assert_eq!(wired.model().unwrap().model_en, "BEAST X");
}

#[test]
fn device_info() {
	let dev = device("1");
	assert_eq!(dev.firmware_version().unwrap(), "0.0.1.30");
	assert_eq!(dev.dongle_firmware_version().unwrap(), "0.0.1.12");
	assert_eq!(dev.battery().unwrap(), Some((72, false)));
	assert_eq!(dev.serial_number().unwrap(), "WLDEMO000000001");
	assert_eq!(dev.profile_count().unwrap(), 3);
	assert_eq!(dev.active_profile().unwrap(), 1);
	assert!(is_unsupported(&dev.dpi_special(1).unwrap_err()));
	assert_eq!(device("HUAN").dpi_special(1).unwrap(), None);
	assert_eq!(device(":wired").battery().unwrap(), Some((72, true)));
}

#[test]
fn profiles_and_names() {
	let dev = device("1");
	let names: Vec<String> = (1..=3)
		.map(|p| read_profile_name(&dev, p).unwrap())
		.collect();
	assert_eq!(names, ["Default", "FPS", "Desktop"]);
	let gbk = encode_profile_name("Work").unwrap();
	dev.query(&build_set_profile_name(2, &gbk)).unwrap();
	assert_eq!(read_profile_name(&dev, 2).unwrap(), "Work");
	assert_eq!(read_profile_name(&dev, 1).unwrap(), "Default");
	let resp = dev.query(&build_get_profile_name(3)).unwrap();
	assert_eq!(crate::extras::parse_profile_name(&resp, dev.h()), "Desktop");
	dev.set_active_profile(3).unwrap();
	assert_eq!(dev.active_profile().unwrap(), 3);
}

#[test]
fn performance_settings_round_trip() {
	let dev = device("1");
	assert_eq!(dev.polling_rate(1).unwrap(), 8000);
	assert_eq!(dev.polling_rate(2).unwrap(), 1000);
	let (active, stages) = dev.dpi_stages(1).unwrap();
	assert_eq!(active, 2);
	let xs: Vec<u16> = stages.iter().map(|s| s.0).collect();
	assert_eq!(xs, [400, 800, 1600, 3200, 6400]);

	dev.set_polling_rate(1, 2000).unwrap();
	dev.set_dpi_stages(1, &[(500, 500), (1200, 1000)]).unwrap();
	dev.set_active_dpi(1, 1).unwrap();
	dev.set_lod(1, 2.0, LOD_MODE_STANDARD).unwrap();
	dev.set_debounce(1, 7).unwrap();
	dev.set_angle_snap(1, true).unwrap();
	dev.set_motion_sync(1, true).unwrap();
	dev.set_ripple_control(1, true).unwrap();
	dev.set_hyper_mode(1, false).unwrap();
	dev.set_turbo_mode(1, true).unwrap();
	dev.set_angle_tune(1, -12).unwrap();
	dev.set_sleep_time(1, 600).unwrap();

	assert_eq!(dev.polling_rate(1).unwrap(), 2000);
	assert_eq!(
		dev.dpi_stages(1).unwrap(),
		(1, vec![(500, 500), (1200, 1000)])
	);
	assert_eq!(dev.lod(1).unwrap(), (2.0, LOD_MODE_STANDARD));
	assert_eq!(dev.debounce(1).unwrap(), 7);
	assert!(dev.angle_snap(1).unwrap());
	assert!(dev.motion_sync(1).unwrap());
	assert!(dev.ripple_control(1).unwrap());
	assert!(!dev.hyper_mode(1).unwrap());
	assert!(dev.turbo_mode(1).unwrap());
	assert_eq!(dev.angle_tune(1).unwrap(), -12);
	assert_eq!(dev.sleep_time(1).unwrap(), 600);

	assert_eq!(dev.polling_rate(2).unwrap(), 1000);
	assert_eq!(dev.dpi_stages(2).unwrap().0, 2);
	assert_eq!(dev.angle_tune(2).unwrap(), 0);
}

#[test]
fn snapshot_restore_round_trip() {
	let dev = device("1");
	let before = Snapshot::take(&dev).unwrap();
	assert_eq!(before.profile_count(), 3);
	assert_eq!(before.serial.as_deref(), Some("WLDEMO000000001"));
	dev.set_debounce(2, 9).unwrap();
	dev.set_dpi_stages(2, &[(1000, 1000)]).unwrap();
	dev.set_active_profile(2).unwrap();
	assert_ne!(ProfileSnapshot::take(&dev, 2), before.profiles[1]);
	assert!(before.restore_to(&dev).is_empty());
	assert_eq!(ProfileSnapshot::take(&dev, 2), before.profiles[1]);
	assert_eq!(dev.active_profile().unwrap(), 1);
}

#[test]
fn profile_and_factory_reset() {
	let dev = device("1");
	dev.set_debounce(1, 9).unwrap();
	dev.set_debounce(2, 9).unwrap();
	dev.query(&build_reset_profile(1)).unwrap();
	assert_eq!(dev.debounce(1).unwrap(), 2);
	assert_eq!(dev.debounce(2).unwrap(), 9);
	dev.set_active_profile(3).unwrap();
	dev.factory_reset().unwrap();
	assert_eq!(dev.debounce(2).unwrap(), 1);
	assert_eq!(dev.active_profile().unwrap(), 1);
}

#[test]
fn toggles_round_trip() {
	let dev = device("1");
	assert!(!get_toggle(&dev, COMBINE, 1).unwrap());
	assert!(is_unsupported(
		&get_toggle(&dev, DPI_INDICATOR, 1).unwrap_err()
	));
	assert!(!get_toggle(&dev, DPI_XY, 1).unwrap());
	set_toggle(&dev, COMBINE, 1, true).unwrap();
	assert!(get_toggle(&dev, COMBINE, 1).unwrap());
	assert!(!get_toggle(&dev, COMBINE, 2).unwrap());
	dev.set_dpi_stages(1, &[(800, 400)]).unwrap();
	set_dpi_xy(&dev, 1, true).unwrap();
	assert!(get_toggle(&dev, DPI_XY, 1).unwrap());
	assert_eq!(dev.dpi_stages(1).unwrap().1, vec![(800, 400)]);
	set_dpi_xy(&dev, 1, false).unwrap();
	assert!(!get_toggle(&dev, DPI_XY, 1).unwrap());
	assert_eq!(dev.dpi_stages(1).unwrap().1, vec![(800, 800)]);
}

#[test]
fn unsupported_commands_are_rejected() {
	let mini = device("MINI PRO");
	let err = crate::macros::macro_size(&mini, 1).unwrap_err();
	assert!(is_unsupported(&err));
	let unknown = base(0x02, 1, 0x01, 0xFE);
	for dev in [&mini, &device("1")] {
		assert!(is_unsupported(&dev.query(&unknown).unwrap_err()));
	}
	let bhop = crate::sensor::build_set_bhop(1, 0, 10);
	assert!(is_unsupported(&mini.query(&bhop).unwrap_err()));
	device("1").query(&bhop).unwrap();
}

#[test]
fn old_protocol_toggles() {
	let mut cfg = DemoConfig::parse("1").unwrap();
	cfg.model.is_new_protocol = "0".into();
	let mut sim = DemoMouse::new(&cfg).without_latency();
	sim.send(&build_toggle_set(COMBINE.0, COMBINE.1, 2, true, false));
	sim.send(&build_toggle_get(COMBINE.0, COMBINE.1, 2, false));
	assert!(parse_toggle(&sim.recv(), 1, false));
}

#[test]
fn dpi_colors_round_trip() {
	let dev = device("1");
	let colors = read_dpi_colors(&dev, 1, 5).unwrap();
	assert_eq!(colors[0], [0xE0, 0x1B, 0x24]);
	assert_eq!(colors[4], [0x35, 0x84, 0xE4]);
	let new = [[1, 2, 3], [4, 5, 6]];
	dev.query(&build_set_dpi_colors(2, &new)).unwrap();
	assert_eq!(read_dpi_colors(&dev, 2, 2).unwrap(), new);
	assert_eq!(read_dpi_colors(&dev, 1, 5).unwrap(), colors);
}

#[test]
fn lighting_round_trip() {
	for hint in ["1", ":wired"] {
		let dev = device(hint);
		let (id, zone) = device_light_target(&dev);
		let (st, pct) = read_light(&dev, id, zone).unwrap();
		assert_eq!((st.effect, st.rgb, pct), (4, [0x35, 0x84, 0xE4], 80));
		assert_eq!(
			crate::extras::decode_light_speed(st.effect, st.speed_raw),
			Some(3)
		);
		write_light(&dev, id, zone, 40, Some((2, 5, [9, 8, 7]))).unwrap();
		let (st, pct) = read_light(&dev, id, zone).unwrap();
		assert_eq!((st.effect, st.rgb, pct), (2, [9, 8, 7], 40));
		assert_eq!(
			crate::extras::decode_light_speed(st.effect, st.speed_raw),
			Some(5)
		);
	}
}

#[test]
fn macro_size_reports_seed() {
	let dev = device("1");
	assert!(crate::macros::macro_size(&dev, 1).unwrap() > 0);
	assert_eq!(crate::macros::macro_size(&dev, 2).unwrap(), 0);
}

#[test]
fn hardware_paths_are_refused() {
	let e = unavailable("firmware updates");
	assert_eq!(
		e.to_string(),
		"firmware updates: not available in demo mode"
	);
}

fn hid_attempts() -> u32 {
	HID_ATTEMPTS.with(|c| c.get())
}

#[test]
fn hid_guard_counts_attempts() {
	let before = hid_attempts();
	assert!(hid_api().is_err());
	assert_eq!(hid_attempts(), before + 1);
}

#[test]
fn demo_paths_never_reach_hid() {
	let before = hid_attempts();
	for hint in ["1", ":wired", "HUAN", "HUAN M", "YING", "MINI PRO"] {
		let dev = device(hint);
		let ev = crate::watch::open_event_node(dev.vid(), dev.pid(), dev.path()).unwrap();
		assert!(ev.is_none());
		let _ = Snapshot::take(&dev);
		#[cfg(feature = "gui")]
		{
			let _ = crate::screen::read_state(&dev);
			let _ = crate::screen::write_state(&dev, true);
			let _ = crate::screen::write_default(&dev, 1);
			let _ = crate::screen::write_touch_link(&dev, true);
			let _ = crate::screen::delete_images(&dev);
			assert!(crate::screen::send_images(&dev, &[], &[], |_, _, _| {}).is_err());
			assert!(crate::update::plan_only(&dev).is_err());
			let _ = crate::update::installed_versions(&dev);
		}
		assert_eq!(hid_attempts(), before, "demo device {hint} reached HidApi");
	}
}

#[cfg(feature = "gui")]
mod gui_api {
	use super::*;

	#[test]
	fn buttons_round_trip() {
		let dev = device("1");
		let list = crate::buttons::api::read_mappings(&dev, 1).unwrap();
		let names: Vec<String> = list.iter().map(|(_, a)| a.to_string()).collect();
		assert_eq!(names, ["left", "right", "middle", "back", "forward"]);
		let back = list[3].1.clone();
		let fwd = list[4].1.clone();
		crate::buttons::api::write_mappings(
			&dev,
			1,
			&[(list[3].0, fwd.clone()), (list[4].0, back.clone())],
		)
		.unwrap();
		let after = crate::buttons::api::read_mappings(&dev, 1).unwrap();
		assert_eq!(after[3].1, fwd);
		assert_eq!(after[4].1, back);
		let other = crate::buttons::api::read_mappings(&dev, 2).unwrap();
		assert_eq!(other[3].1, back);
	}

	#[test]
	fn dongle_buttons_and_receiver_eid() {
		let dev = device("YING");
		let list = crate::buttons::api::read_mappings(&dev, 1).unwrap();
		assert_eq!(list.len(), 8);
		let dongle: Vec<String> = list[5..].iter().map(|(_, a)| a.to_string()).collect();
		assert!(dongle.iter().all(|s| !s.is_empty()));
		assert_eq!(
			crate::buttons::api::read_mappings(&device("1"), 1)
				.unwrap()
				.len(),
			5
		);
	}

	#[test]
	fn macros_round_trip() {
		let dev = device("1");
		let slots = crate::macros::list_slots(&dev).unwrap();
		assert_eq!(slots[0].name, "Reload");
		assert!(!slots[0].empty);
		assert!(slots[1..].iter().all(|s| s.empty));
		let m = crate::macros::read_macro(&dev, 1).unwrap();
		assert_eq!(
			m.events,
			[
				"+r",
				"30ms",
				"-r",
				"200ms",
				"+mouse:left",
				"20ms",
				"-mouse:left"
			]
		);
		let tokens: Vec<String> = (0..40)
			.flat_map(|_| ["+lctrl", "10ms", "+c", "-c", "-lctrl"])
			.map(String::from)
			.collect();
		let enc = crate::macros::encode_tokens(&tokens).unwrap();
		assert!(enc.data.len() > 100);
		let (name, size) =
			crate::macros::save_macro(&dev, 2, &enc.data, Some("Copy".into())).unwrap();
		assert_eq!((name.as_str(), size as usize), ("Copy", enc.data.len()));
		let m = crate::macros::read_macro(&dev, 2).unwrap();
		assert_eq!((m.name.as_str(), m.events), ("Copy", enc.tokens));
		crate::macros::rename_macro(&dev, 2, "Paste").unwrap();
		assert_eq!(crate::macros::list_slots(&dev).unwrap()[1].name, "Paste");
		crate::macros::delete_macro(&dev, 1).unwrap();
		let slots = crate::macros::list_slots(&dev).unwrap();
		assert!(slots[0].empty);
		assert_eq!(slots[0].name, "Macro 1");
	}

	#[test]
	fn macro_support_by_model() {
		use crate::macros::supports_macros;
		assert_eq!(supports_macros(&device("MINI PRO")), Some(false));
		assert_eq!(supports_macros(&device("1")), Some(true));
	}

	#[test]
	fn preview_follows_the_curve_while_on() {
		let cfg = DemoConfig::parse("1").unwrap();
		let sim = Arc::new(Mutex::new(DemoMouse::new(&cfg).without_latency()));
		let dev = Device::from_backend(Backend::Demo(sim.clone()), cfg.entry()).unwrap();
		let half = std::f64::consts::PI / 3.0;
		let sample = |t: f64| sim.lock().unwrap().preview_sample(t);
		assert_eq!(sample(half), None);
		crate::sensor::write_preview(&dev, true).unwrap();
		assert_eq!(sample(half), Some((60, 1.0)));
		crate::sensor::write_dynamic(&dev, 1, true, &[(0, 100), (40, 200), (80, 400)]).unwrap();
		let (speed, ratio) = sample(half).unwrap();
		assert_eq!(speed, 60);
		assert!((ratio - 3.0).abs() < 0.01);
		crate::sensor::write_preview(&dev, false).unwrap();
		assert_eq!(sample(half), None);
	}

	#[test]
	fn sensor_round_trip() {
		let dev = device("1");
		assert_eq!(crate::sensor::read_bhop(&dev, 1).unwrap(), (0, 10));
		crate::sensor::write_bhop(&dev, 1, 2, 250).unwrap();
		assert_eq!(crate::sensor::read_bhop(&dev, 1).unwrap(), (2, 250));
		assert_eq!(crate::sensor::read_cog(&dev, 1).unwrap(), (0, 0));
		crate::sensor::write_cog(&dev, 1, 3, -2).unwrap();
		assert_eq!(crate::sensor::read_cog(&dev, 1).unwrap(), (3, -2));
		assert_eq!(crate::sensor::read_cog(&dev, 2).unwrap(), (0, 0));
		let (on, points) = crate::sensor::read_dynamic(&dev, 1).unwrap();
		assert!(!on);
		assert_eq!(points, [(0, 100), (30, 125), (60, 150)]);
		let new = [(0, 80), (50, 100), (100, 200), (200, 400)];
		crate::sensor::write_dynamic(&dev, 1, true, &new).unwrap();
		assert_eq!(
			crate::sensor::read_dynamic(&dev, 1).unwrap(),
			(true, new.to_vec())
		);
		assert!(!crate::sensor::read_preview(&dev).unwrap());
		crate::sensor::write_preview(&dev, true).unwrap();
		assert!(crate::sensor::read_preview(&dev).unwrap());
		assert_eq!(crate::sensor::read_dynamic(&dev, 1).unwrap().1, new);
	}

	#[test]
	fn screen_round_trip() {
		let dev = device("1");
		let st = crate::screen::read_state(&dev).unwrap();
		assert!(st.screen);
		assert_eq!(st.default, 1);
		crate::screen::write_default(&dev, 3).unwrap();
		assert_eq!(crate::screen::read_state(&dev).unwrap().default, 3);
		if st.touch.is_some() {
			crate::screen::write_touch_link(&dev, false).unwrap();
			assert_eq!(crate::screen::read_state(&dev).unwrap().touch, Some(false));
		}
		let huan = device("HUAN");
		assert_eq!(crate::screen::read_state(&huan).unwrap().mic, Some(true));
		crate::screen::write_mic(&huan, false).unwrap();
		assert_eq!(crate::screen::read_state(&huan).unwrap().mic, Some(false));
		crate::screen::delete_images(&dev).unwrap();
		let err = crate::screen::send_images(&dev, &[], &[], |_, _, _| {}).unwrap_err();
		assert!(err.to_string().contains("demo mode"));
	}

	#[test]
	fn firmware_paths() {
		let dev = device("1");
		let err = crate::update::plan_only(&dev).unwrap_err();
		assert!(err.to_string().contains("demo mode"));
		let inst = crate::update::installed_versions(&dev).unwrap();
		assert_eq!(inst.versions.mcu0.as_deref(), Some("0.0.1.12"));
		assert_eq!(
			inst.versions.mcu1.as_deref(),
			inst.two_mcus.then_some("0.0.1.12")
		);
	}
}
