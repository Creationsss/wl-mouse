use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};

#[cfg(unix)]
fn current_uid() -> u32 {
	unsafe { libc::getuid() }
}

fn base_dir() -> PathBuf {
	if let Some(p) = std::env::var_os("XDG_RUNTIME_DIR")
		.map(PathBuf::from)
		.filter(|p| p.is_absolute() && p.is_dir())
	{
		return p.join("wl-mouse");
	}
	#[cfg(unix)]
	{
		std::env::temp_dir().join(format!("wl-mouse-{}", current_uid()))
	}
	#[cfg(not(unix))]
	{
		std::env::temp_dir().join("wl-mouse")
	}
}

#[cfg(unix)]
fn ensure_private_dir(dir: &Path) -> Result<()> {
	use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
	match std::fs::DirBuilder::new().mode(0o700).create(dir) {
		Ok(()) => {}
		Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
		Err(e) => return Err(e).with_context(|| format!("cannot create {}", dir.display())),
	}
	let meta = std::fs::symlink_metadata(dir)
		.with_context(|| format!("cannot inspect {}", dir.display()))?;
	if meta.file_type().is_symlink() || !meta.is_dir() {
		bail!(
			"{} is not a directory (refusing to follow a symlink)",
			dir.display()
		);
	}
	if meta.uid() != current_uid() {
		bail!(
			"{} is owned by another user; refusing to use it",
			dir.display()
		);
	}
	if meta.mode() & 0o077 != 0 {
		std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
			.with_context(|| format!("cannot restrict permissions of {}", dir.display()))?;
	}
	Ok(())
}

#[cfg(not(unix))]
fn ensure_private_dir(dir: &Path) -> Result<()> {
	std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))
}

pub fn runtime_dir() -> PathBuf {
	static DIR: OnceLock<PathBuf> = OnceLock::new();
	DIR.get_or_init(base_dir).clone()
}

pub fn private_dir() -> Result<PathBuf> {
	let dir = runtime_dir();
	ensure_private_dir(&dir)?;
	Ok(dir)
}

fn private_open_options() -> OpenOptions {
	let mut o = OpenOptions::new();
	#[cfg(unix)]
	{
		use std::os::unix::fs::OpenOptionsExt;
		o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
	}
	o
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
	let dir = path
		.parent()
		.context("state file has no parent directory")?;
	ensure_private_dir(dir)?;
	let mut last_err = None;
	for attempt in 0..16u32 {
		let nonce = std::time::SystemTime::now()
			.duration_since(std::time::UNIX_EPOCH)
			.map(|d| d.subsec_nanos())
			.unwrap_or(0)
			^ attempt.wrapping_mul(0x9E37_79B9);
		let tmp = dir.join(format!(
			".{}.{}.{:08x}.tmp",
			path.file_name().and_then(|n| n.to_str()).unwrap_or("state"),
			std::process::id(),
			nonce
		));
		let file = private_open_options()
			.write(true)
			.create_new(true)
			.open(&tmp);
		match file {
			Ok(mut f) => {
				let res = f
					.write_all(bytes)
					.and_then(|_| f.sync_all())
					.and_then(|_| std::fs::rename(&tmp, path));
				if let Err(e) = res {
					let _ = std::fs::remove_file(&tmp);
					return Err(e).with_context(|| format!("cannot write {}", path.display()));
				}
				return Ok(());
			}
			Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some(e),
			Err(e) => return Err(e).with_context(|| format!("cannot create {}", tmp.display())),
		}
	}
	Err(last_err
		.map(anyhow::Error::from)
		.unwrap_or_else(|| anyhow::anyhow!("cannot create temp file")))
	.with_context(|| format!("cannot write {}", path.display()))
}

pub(crate) fn sanitize(key: &str) -> String {
	key.chars()
		.map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
		.collect()
}

pub struct LockGuard {
	file: File,
}

impl Drop for LockGuard {
	fn drop(&mut self) {
		let _ = self.file.unlock();
	}
}

fn open_lock(name: &str) -> Result<File> {
	let dir = private_dir()?;
	let path = dir.join(format!("{}.lock", sanitize(name)));
	private_open_options()
		.create(true)
		.truncate(false)
		.read(true)
		.write(true)
		.open(&path)
		.with_context(|| format!("cannot open lock file {}", path.display()))
}

pub fn device_lock(key: &str) -> Result<LockGuard> {
	let file = open_lock(&format!("dev-{key}"))?;
	file.lock().context("cannot lock device")?;
	Ok(LockGuard { file })
}

pub fn try_named_lock(name: &str) -> Result<Option<LockGuard>> {
	let file = open_lock(name)?;
	match file.try_lock() {
		Ok(()) => Ok(Some(LockGuard { file })),
		Err(std::fs::TryLockError::WouldBlock) => Ok(None),
		Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
	}
}

pub fn named_lock(name: &str) -> Result<LockGuard> {
	let file = open_lock(name)?;
	file.lock().context("cannot take lock")?;
	Ok(LockGuard { file })
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn write_private_is_atomic_and_private() {
		let dir = std::env::temp_dir().join(format!("wl-mouse-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let file = dir.join("state.json");
		write_private(&file, b"one").unwrap();
		write_private(&file, b"two").unwrap();
		assert_eq!(std::fs::read(&file).unwrap(), b"two");
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			let mode = std::fs::metadata(&file).unwrap().permissions().mode();
			assert_eq!(mode & 0o077, 0);
			let dmode = std::fs::metadata(&dir).unwrap().permissions().mode();
			assert_eq!(dmode & 0o077, 0);
		}
		let leftovers = std::fs::read_dir(&dir).unwrap().count();
		assert_eq!(leftovers, 1);
		std::fs::remove_dir_all(&dir).unwrap();
	}

	#[cfg(unix)]
	#[test]
	fn refuses_symlinked_dir() {
		let base = std::env::temp_dir().join(format!("wl-mouse-link-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&base);
		std::fs::create_dir_all(base.join("real")).unwrap();
		std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
		assert!(ensure_private_dir(&base.join("link")).is_err());
		std::fs::remove_dir_all(&base).unwrap();
	}
}
