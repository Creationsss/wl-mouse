use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use super::channel::{sleep_ms, Lcd, COMMON_DELAY_MS};
use super::commands::open_screen;
use super::packets::{
	build_image_packets, build_image_to_fw_check, build_locate_image, build_update_finish,
};
use super::prepare::{check_total_size, prepare_image, screen_kind, Image, ScreenKind};
use crate::device::Device;

pub(crate) fn load_images(files: &[PathBuf], kind: ScreenKind) -> Result<Vec<Image>> {
	let mut images = Vec::with_capacity(files.len());
	for f in files {
		let name = f.display().to_string();
		let data = std::fs::read(f).with_context(|| format!("cannot read {name}"))?;
		images.push(prepare_image(&name, data, kind)?);
	}
	check_total_size(&images, kind)?;
	Ok(images)
}

pub(crate) fn send_images(
	dev: &Device,
	images: &[Image],
	files: &[PathBuf],
	mut progress: impl FnMut(usize, usize, usize),
) -> Result<()> {
	if dev.is_demo() {
		return Err(crate::demo::unavailable("uploading screen images"));
	}
	let lcd = Lcd::open(dev)?;
	let size = lcd.size();
	let (delay, rereads) = if lcd.wide.is_some() {
		(2, 500)
	} else {
		(10, 30)
	};
	let _g = crate::lock::device_lock(lcd.key())?;
	lcd.exchange_lenient(&build_locate_image(size, 2))?;
	for (n, img) in images.iter().enumerate() {
		let pkts = build_image_packets(size, img.w, img.h, img.ty, &img.data);
		let count = pkts.len();
		for (k, p) in pkts.iter().enumerate() {
			lcd.exchange(p, 0, delay, rereads).with_context(|| {
				let name = files.get(n).map(|f| f.display().to_string());
				format!(
					"upload of {} failed at packet {k}/{count}",
					name.unwrap_or_else(|| format!("image {}", n + 1))
				)
			})?;
			progress(n, k, count);
		}
		progress(n, count, count);
		sleep_ms(50);
		let _ = lcd.exchange(
			&build_image_to_fw_check(size),
			COMMON_DELAY_MS,
			COMMON_DELAY_MS,
			30,
		);
		sleep_ms(50);
	}
	lcd.exchange_lenient(&build_update_finish(size))
}

pub(super) fn upload(path: Option<&str>, json: bool, files: Vec<PathBuf>, yes: bool) -> Result<()> {
	let dev = open_screen(path)?;
	if dev.is_demo() {
		return Err(crate::demo::unavailable("uploading screen images"));
	}
	let Some(kind) = screen_kind(&dev) else {
		bail!("unknown model: cannot tell which image format the dongle screen takes");
	};
	let images = load_images(&files, kind)?;
	let total: usize = images.iter().map(|i| i.data.len()).sum();
	if !yes
		&& !crate::confirm(&format!(
			"Upload {} image(s) ({} KB) to the {} dongle screen?",
			images.len(),
			total.div_ceil(1024),
			dev.name
		))? {
		bail!("aborted");
	}
	let n_images = images.len();
	let mut last = (usize::MAX, usize::MAX);
	send_images(&dev, &images, &files, |n, k, count| {
		if k == count {
			crate::elog_inline!("\rImage {}/{}: 100%\n", n + 1, n_images);
			return;
		}
		let pct = k * 100 / count;
		if last != (n, pct) {
			last = (n, pct);
			crate::elog_inline!("\rImage {}/{}: {pct:3}%", n + 1, n_images);
		}
	})?;
	crate::print_output(
		serde_json::json!({ "uploaded": images.len(), "bytes": total }),
		json,
		|_| crate::out!("Uploaded {} image(s)", images.len()),
	)
}
