mod events;
mod page;
mod pages;
mod widgets;
mod window;
mod worker;

use adw::prelude::*;
use anyhow::{bail, Result};
use clap::Args;

pub const APP_ID: &str = "io.github.wl_mouse.WlMouse";

#[derive(Args, Debug, Default)]
pub struct GuiArgs {}

pub fn run(path: Option<&str>, _json: bool, _args: GuiArgs) -> Result<()> {
	std::env::remove_var("GTK_THEME");
	gtk::init().map_err(|e| anyhow::anyhow!("cannot start GTK (is a display available?): {e}"))?;
	let app = adw::Application::builder().application_id(APP_ID).build();
	app.connect_startup(|app| {
		app.set_accels_for_action("win.reload", &["F5", "<Control>r"]);
		app.set_accels_for_action("win.apply", &["<Control>s"]);
	});
	let path = path.map(str::to_string);
	app.connect_activate(move |app| match app.active_window() {
		Some(w) => w.present(),
		None => window::build(app, path.clone()),
	});
	let code = app.run_with_args::<&str>(&[]);
	if code != gtk::glib::ExitCode::SUCCESS {
		bail!("the GUI exited with an error");
	}
	Ok(())
}
