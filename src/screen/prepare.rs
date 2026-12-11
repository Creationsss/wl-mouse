use anyhow::{bail, Context, Result};

use super::image::{
	decode_bmp, decode_ppm, gif_dims, jpeg_dims, png_dims, rgb_to_rgb565, sniff, ImgFormat,
};
use crate::device::Device;
use crate::models::Model;

const IMG_RGB565: u8 = 1;
const IMG_PNG: u8 = 2;
const IMG_JPEG: u8 = 3;
const IMG_GIF: u8 = 4;
const ROUND_GIF_SIZE: u16 = 224;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScreenKind {
	Rect { w: u16, h: u16 },
	Round { w: u16, h: u16 },
}

impl ScreenKind {
	pub fn limit_kb(self) -> usize {
		match self {
			ScreenKind::Rect { .. } => 13 * 1024,
			ScreenKind::Round { .. } => 650,
		}
	}
}

pub(super) fn screen_kind(dev: &Device) -> Option<ScreenKind> {
	kind_for_model(dev.model()?)
}

pub(crate) fn kind_for_model(m: &Model) -> Option<ScreenKind> {
	if m.is_folder("WL_X_V2") {
		let (w, h) = m.screen_size().unwrap_or((320, 170));
		return Some(ScreenKind::Rect { w, h });
	}
	if m.screen() {
		let (w, h) = m.screen_size().unwrap_or((360, 360));
		return Some(ScreenKind::Round { w, h });
	}
	None
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
	pub w: u16,
	pub h: u16,
	pub ty: u8,
	pub data: Vec<u8>,
}

fn check_dims(name: &str, got: Option<(u32, u32)>, w: u16, h: u16) -> Result<()> {
	match got {
		Some((gw, gh)) if gw == w as u32 && gh == h as u32 => Ok(()),
		Some((gw, gh)) => bail!("{name}: image is {gw}x{gh}, the screen needs exactly {w}x{h}"),
		None => bail!("{name}: cannot read the image dimensions"),
	}
}

pub fn prepare_image(name: &str, data: Vec<u8>, kind: ScreenKind) -> Result<Image> {
	let fmt = sniff(&data);
	match kind {
		ScreenKind::Rect { w, h } => {
			let (dims, ty) = match fmt {
				ImgFormat::Gif => (gif_dims(&data), IMG_GIF),
				ImgFormat::Jpeg => (jpeg_dims(&data), IMG_JPEG),
				ImgFormat::Png => (png_dims(&data), IMG_PNG),
				_ => bail!("{name}: this screen takes PNG, JPEG or GIF files of {w}x{h}"),
			};
			check_dims(name, dims, w, h)?;
			Ok(Image { w, h, ty, data })
		}
		ScreenKind::Round { w, h } => {
			let (img_w, img_h, rgb) = match fmt {
				ImgFormat::Gif => {
					let s = ROUND_GIF_SIZE;
					check_dims(name, gif_dims(&data), s, s)?;
					return Ok(Image {
						w: s,
						h: s,
						ty: IMG_GIF,
						data,
					});
				}
				ImgFormat::Bmp => decode_bmp(&data).with_context(|| name.to_string())?,
				ImgFormat::Ppm => decode_ppm(&data).with_context(|| name.to_string())?,
				_ if data.len() == w as usize * h as usize * 2 => {
					return Ok(Image {
						w,
						h,
						ty: IMG_RGB565,
						data,
					});
				}
				_ => bail!(
					"{name}: this screen takes a {w}x{h} BMP/PPM (converted to RGB565), a raw \
					 big-endian RGB565 file of {} bytes, or a {ROUND_GIF_SIZE}x{ROUND_GIF_SIZE} GIF \
					 (e.g. `magick in.png -resize {w}x{h}! out.bmp`)",
					w as usize * h as usize * 2
				),
			};
			check_dims(name, Some((img_w, img_h)), w, h)?;
			Ok(Image {
				w,
				h,
				ty: IMG_RGB565,
				data: rgb_to_rgb565(&rgb),
			})
		}
	}
}

pub fn check_total_size(images: &[Image], kind: ScreenKind) -> Result<()> {
	let kb: f64 = images.iter().map(|i| i.data.len() as f64 / 1024.0).sum();
	if kb >= kind.limit_kb() as f64 {
		bail!(
			"images total {:.0} KB, the dongle accepts less than {} KB",
			kb,
			kind.limit_kb()
		);
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::super::image::tests::{gif_header, jpeg_header, png_header};
	use super::*;

	#[test]
	fn prepare_rect_images() {
		let k = ScreenKind::Rect { w: 320, h: 170 };
		assert_eq!(
			prepare_image("a", png_header(320, 170), k).unwrap().ty,
			IMG_PNG
		);
		assert_eq!(
			prepare_image("a", jpeg_header(320, 170), k).unwrap().ty,
			IMG_JPEG
		);
		assert_eq!(
			prepare_image("a", gif_header(320, 170), k).unwrap().ty,
			IMG_GIF
		);
		assert!(prepare_image("a", png_header(360, 360), k).is_err());
		assert!(prepare_image("a", b"BM".to_vec(), k).is_err());
	}

	#[test]
	fn prepare_round_images() {
		let k = ScreenKind::Round { w: 2, h: 1 };
		let mut ppm = b"P6\n# c\n2 1\n255\n".to_vec();
		ppm.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
		let img = prepare_image("a", ppm, k).unwrap();
		assert_eq!(img.ty, IMG_RGB565);
		assert_eq!(img.data, vec![0xF8, 0x00, 0x00, 0x1F]);
		let raw = prepare_image("a", vec![1, 2, 3, 4], k).unwrap();
		assert_eq!((raw.ty, raw.w, raw.h), (IMG_RGB565, 2, 1));
		let gif = prepare_image("a", gif_header(224, 224), k).unwrap();
		assert_eq!((gif.ty, gif.w, gif.h), (IMG_GIF, 224, 224));
		assert!(prepare_image("a", gif_header(360, 360), k).is_err());
		assert!(prepare_image("a", png_header(2, 1), k).is_err());
	}

	#[test]
	fn total_size_limit() {
		let k = ScreenKind::Round { w: 360, h: 360 };
		let img = Image {
			w: 360,
			h: 360,
			ty: 1,
			data: vec![0; 360 * 360 * 2],
		};
		assert!(check_total_size(&[img.clone(), img.clone()], k).is_ok());
		assert!(check_total_size(&[img.clone(), img.clone(), img], k).is_err());
	}
}
