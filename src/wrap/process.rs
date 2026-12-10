use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcStat {
	pub pid: u32,
	pub ppid: u32,
	pub state: char,
	pub start: u64,
}

pub fn parse_stat(text: &str) -> Option<ProcStat> {
	let open = text.find('(')?;
	let close = text.rfind(')')?;
	let pid = text[..open].trim().parse().ok()?;
	let rest: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
	Some(ProcStat {
		pid,
		state: rest.first()?.chars().next()?,
		ppid: rest.get(1)?.parse().ok()?,
		start: rest.get(19)?.parse().ok()?,
	})
}

pub fn read_stat(pid: u32) -> Option<ProcStat> {
	parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Owner {
	pub(super) pid: u32,
	#[serde(default)]
	pub(super) start: Option<u64>,
}

impl Owner {
	pub(super) fn me() -> Self {
		let pid = std::process::id();
		Owner {
			pid,
			start: read_stat(pid).map(|s| s.start),
		}
	}
}

pub(super) fn owner_alive(o: &Owner) -> bool {
	if Path::new("/proc/self/stat").exists() {
		return read_stat(o.pid)
			.is_some_and(|s| s.state != 'Z' && o.start.is_none_or(|st| st == s.start));
	}
	pid_alive(o.pid)
}

#[cfg(unix)]
pub(super) fn pid_alive(pid: u32) -> bool {
	let Ok(pid) = libc::pid_t::try_from(pid) else {
		return false;
	};
	let r = unsafe { libc::kill(pid, 0) };
	r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
pub(super) fn pid_alive(_pid: u32) -> bool {
	true
}

pub fn exit_code(status: ExitStatus) -> i32 {
	if let Some(c) = status.code() {
		return c;
	}
	#[cfg(unix)]
	{
		use std::os::unix::process::ExitStatusExt;
		if let Some(s) = status.signal() {
			return 128 + s;
		}
	}
	1
}

pub(super) fn find_in_path(name: &str, path_var: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
	let is_exec = |p: &Path| {
		let Ok(md) = std::fs::metadata(p) else {
			return false;
		};
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			md.is_file() && md.permissions().mode() & 0o111 != 0
		}
		#[cfg(not(unix))]
		{
			md.is_file()
		}
	};
	if name.contains('/') {
		let p = PathBuf::from(name);
		return is_exec(&p).then_some(p);
	}
	std::env::split_paths(path_var?)
		.map(|d| {
			if d.as_os_str().is_empty() {
				PathBuf::from(".").join(name)
			} else {
				d.join(name)
			}
		})
		.find(|p| is_exec(p))
}

pub(super) fn resolve_command(cmd: &[String]) -> Result<()> {
	let name = cmd.first().ok_or_else(|| anyhow!("no command given"))?;
	if cfg!(unix) && find_in_path(name, std::env::var_os("PATH").as_deref()).is_none() {
		bail!("command not found or not executable: {name}");
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stat_parsing() {
		let text = "1234 (my (weird) game) S 1200 1234 1200 0 -1 4194560 100 0 0 0 5 3 0 0 20 0 4 0 987654 1000 100 18446744073709551615";
		assert_eq!(
			parse_stat(text),
			Some(ProcStat {
				pid: 1234,
				ppid: 1200,
				state: 'S',
				start: 987654,
			})
		);
		assert_eq!(parse_stat("garbage"), None);
		let me = read_stat(std::process::id()).unwrap();
		assert_eq!(me.pid, std::process::id());
		assert!(owner_alive(&Owner::me()));
		assert!(!owner_alive(&Owner {
			pid: std::process::id(),
			start: Some(me.start + 1),
		}));
	}

	#[cfg(unix)]
	#[test]
	fn exit_codes() {
		use std::os::unix::process::ExitStatusExt;
		assert_eq!(exit_code(ExitStatus::from_raw(0)), 0);
		assert_eq!(exit_code(ExitStatus::from_raw(3 << 8)), 3);
		assert_eq!(exit_code(ExitStatus::from_raw(libc::SIGKILL)), 137);
		assert_eq!(exit_code(ExitStatus::from_raw(libc::SIGTERM)), 143);
		assert_eq!(exit_code(ExitStatus::from_raw(libc::SIGINT)), 130);
	}

	#[cfg(unix)]
	#[test]
	fn command_lookup() {
		let path = std::ffi::OsString::from("/nonexistent:/bin:/usr/bin");
		assert!(find_in_path("sh", Some(&path)).is_some());
		assert!(find_in_path("definitely-not-a-command-xyz", Some(&path)).is_none());
		assert!(find_in_path("/bin/sh", None).is_some());
		assert!(find_in_path("/etc/hostname-nope", None).is_none());
		assert!(resolve_command(&["definitely-not-a-command-xyz".into()]).is_err());
	}
}
