use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};

fn socket_dir() -> Result<PathBuf> {
	let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").map_err(|_| {
		anyhow!("--focus requires Hyprland (HYPRLAND_INSTANCE_SIGNATURE is not set)")
	})?;
	let runtime = std::env::var("XDG_RUNTIME_DIR")
		.map_err(|_| anyhow!("--focus requires Hyprland (XDG_RUNTIME_DIR is not set)"))?;
	Ok(PathBuf::from(runtime).join("hypr").join(sig))
}

fn normalize_addr(addr: &str) -> String {
	addr.trim()
		.trim_start_matches("0x")
		.trim_start_matches("0X")
		.to_lowercase()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
	Active(Option<String>),
	Open(String),
	Close(String),
}

fn parse_event(line: &str) -> Option<Event> {
	let line = line.trim_end_matches(['\n', '\r']);
	let (name, data) = line.split_once(">>")?;
	match name {
		"activewindowv2" => {
			let a = normalize_addr(data);
			Some(Event::Active((!a.is_empty()).then_some(a)))
		}
		"openwindow" => Some(Event::Open(normalize_addr(
			data.split(',').next().unwrap_or(""),
		))),
		"closewindow" => Some(Event::Close(normalize_addr(data))),
		_ => None,
	}
}

#[derive(Debug)]
pub enum Poll {
	Event(Event),
	Idle,
	Closed(String),
}

pub struct FocusMonitor {
	reader: BufReader<UnixStream>,
	buf: Vec<u8>,
}

impl FocusMonitor {
	pub fn connect() -> Result<Self> {
		let path = socket_dir()?.join(".socket2.sock");
		let socket = UnixStream::connect(&path).with_context(|| {
			format!(
				"--focus requires Hyprland: cannot connect to {} (is Hyprland running?)",
				path.display()
			)
		})?;
		socket.set_read_timeout(Some(Duration::from_millis(100)))?;
		Ok(Self {
			reader: BufReader::new(socket),
			buf: Vec::new(),
		})
	}

	pub fn poll(&mut self) -> Poll {
		match self.reader.read_until(b'\n', &mut self.buf) {
			Ok(0) => Poll::Closed("Hyprland closed the event socket".into()),
			Ok(_) if self.buf.ends_with(b"\n") => {
				let event = parse_event(&String::from_utf8_lossy(&self.buf));
				self.buf.clear();
				event.map_or(Poll::Idle, Poll::Event)
			}
			Ok(_) => Poll::Idle,
			Err(e)
				if matches!(
					e.kind(),
					ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
				) =>
			{
				Poll::Idle
			}
			Err(e) => Poll::Closed(format!("Hyprland event socket error: {e}")),
		}
	}
}

fn hyprctl(request: &str) -> Result<serde_json::Value> {
	let what = format!("hyprctl {request}");
	let output = std::process::Command::new("hyprctl")
		.args([request, "-j"])
		.output()
		.with_context(|| format!("cannot run {what}"))?;
	let stdout = String::from_utf8_lossy(&output.stdout);
	if !output.status.success() {
		let stderr = String::from_utf8_lossy(&output.stderr);
		let msg = if stderr.trim().is_empty() {
			stdout.trim()
		} else {
			stderr.trim()
		};
		bail!("{what} failed ({}): {msg}", output.status);
	}
	serde_json::from_str(&stdout)
		.with_context(|| format!("{what} returned unexpected output: {}", stdout.trim()))
}

fn clients() -> Result<Vec<(String, u32)>> {
	let v = hyprctl("clients")?;
	let list = v
		.as_array()
		.ok_or_else(|| anyhow!("hyprctl clients did not return a list"))?;
	Ok(parse_clients(list))
}

fn parse_clients(list: &[serde_json::Value]) -> Vec<(String, u32)> {
	list.iter()
		.filter_map(|c| {
			let addr = c["address"].as_str()?;
			let pid = u32::try_from(c["pid"].as_i64()?).ok()?;
			Some((normalize_addr(addr), pid))
		})
		.collect()
}

pub fn active_window() -> Result<Option<String>> {
	let v = hyprctl("activewindow")?;
	Ok(v["address"]
		.as_str()
		.map(normalize_addr)
		.filter(|a| !a.is_empty()))
}

fn process_tree(root: u32, parents: &[(u32, u32)]) -> HashSet<u32> {
	let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
	for &(pid, ppid) in parents {
		children.entry(ppid).or_default().push(pid);
	}
	let mut seen = HashSet::from([root]);
	let mut stack = vec![root];
	while let Some(p) = stack.pop() {
		for &c in children.get(&p).map(Vec::as_slice).unwrap_or(&[]) {
			if seen.insert(c) {
				stack.push(c);
			}
		}
	}
	seen
}

fn all_parents() -> Vec<(u32, u32)> {
	let Ok(dir) = std::fs::read_dir("/proc") else {
		return Vec::new();
	};
	dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
		.filter_map(|pid| crate::wrap::read_stat(pid).map(|s| (s.pid, s.ppid)))
		.collect()
}

pub fn windows_of_tree(root: u32) -> Result<HashSet<String>> {
	let tree = process_tree(root, &all_parents());
	Ok(match_windows(&clients()?, &tree))
}

fn match_windows(clients: &[(String, u32)], tree: &HashSet<u32>) -> HashSet<String> {
	clients
		.iter()
		.filter(|(_, pid)| tree.contains(pid))
		.map(|(a, _)| a.clone())
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn events() {
		assert_eq!(
			parse_event("activewindowv2>>55d1c0a0\n"),
			Some(Event::Active(Some("55d1c0a0".into())))
		);
		assert_eq!(parse_event("activewindowv2>>"), Some(Event::Active(None)));
		assert_eq!(
			parse_event("openwindow>>abc123,2,steam_app_1,Game, with comma"),
			Some(Event::Open("abc123".into()))
		);
		assert_eq!(
			parse_event("closewindow>>ABC123"),
			Some(Event::Close("abc123".into()))
		);
		assert_eq!(parse_event("activewindow>>kitty,title"), None);
		assert_eq!(parse_event("garbage"), None);
	}

	#[test]
	fn tree_walk() {
		let parents = [
			(1, 0),
			(100, 1),
			(101, 100),
			(102, 101),
			(103, 101),
			(200, 1),
			(201, 200),
			(104, 103),
		];
		let t = process_tree(100, &parents);
		assert_eq!(t, HashSet::from([100, 101, 102, 103, 104]));
		assert_eq!(process_tree(999, &parents), HashSet::from([999]));
	}

	#[test]
	fn window_matching() {
		let list: Vec<serde_json::Value> = serde_json::from_str(
			r#"[{"address":"0x5a1","pid":101},{"address":"0x5a2","pid":200},{"address":"0x5a3","pid":104},{"address":"0x5a4","pid":-1}]"#,
		)
		.unwrap();
		let clients = parse_clients(&list);
		assert_eq!(clients.len(), 3);
		let tree = HashSet::from([100, 101, 104]);
		assert_eq!(
			match_windows(&clients, &tree),
			HashSet::from(["5a1".to_string(), "5a3".to_string()])
		);
	}
}
