# wl-mouse

CLI tool and GTK window for WLmouse gaming mice. Configure DPI, polling rate, LOD, buttons, macros, lighting, the dongle screen and firmware without the browser-based web app.

## Supported Devices

HUAN, HUAN M, BEAST MIAO, STRIDER, YING, SWORD X, BEAST MINI, BEAST MINI PRO, BEAST MAX, BEAST X, BEAST X PRO, BEAST G, BEAST X V2.

Connections: wired, 8K/4K dongle and 1K dongle (including the `373E:0065` 1K dongle). Model-specific features (lighting, dongle screen, BHop, dynamic DPI, ...) are only offered where the model supports them.

## Install

Download a prebuilt binary from [releases](https://heliopolis.live/creations/wl-mouse/releases): `wl-mouse-linux-x86_64` includes the [graphical window](#graphical-window) and needs GTK 4.16+ and libadwaita 1.7+ installed, `wl-mouse-cli-linux-x86_64` is CLI-only. Then set up [permissions](#permissions).

### Nix (Flakes)

#### Run without installing

```bash
nix run git+https://heliopolis.live/creations/wl-mouse.git -- --help
```

#### Development Shell

Includes the Rust toolchain and system dependencies:

```bash
nix develop
cargo run -- --help
```

#### Install to user profile

```bash
nix profile install git+https://heliopolis.live/creations/wl-mouse.git
```

The udev rule is not active for profile installs; see [permissions](#permissions).

#### Add to NixOS Configuration (recommended)

The module installs the binary and the udev rule:

```nix
{
  inputs.wl-mouse.url = "git+https://heliopolis.live/creations/wl-mouse.git";

  outputs = { self, nixpkgs, wl-mouse, ... }: {
    nixosConfigurations.your-hostname = nixpkgs.lib.nixosSystem {
      modules = [
        wl-mouse.nixosModules.default
        { programs.wl-mouse.enable = true; }
      ];
    };
  };
}
```

Or without the module:

```nix
({ pkgs, ... }: let
  wl = wl-mouse.packages.${pkgs.stdenv.hostPlatform.system}.default;
in {
  environment.systemPackages = [ wl ];
  services.udev.packages = [ wl ];
})
```

### From source

```
cargo install --locked --path .
sudo install -Dm644 udev/70-wl-mouse.rules /etc/udev/rules.d/70-wl-mouse.rules
```

Requires Rust 1.92 or newer, `pkg-config` and `libudev-dev` (or `eudev-libudev-devel` on Void) for hidapi, plus GTK 4.16+ and libadwaita 1.7+ development files for the GUI (`libgtk-4-dev libadwaita-1-dev` on Debian/Ubuntu, `gtk4-devel libadwaita-devel` on Void/Fedora). For a CLI-only build without GTK:

```
cargo install --locked --path . --no-default-features
```

On Nix, `packages.wl-mouse-cli` is the CLI-only build. To get a menu entry, install `data/wl-mouse.desktop` to `~/.local/share/applications/`.

## Usage

The device is auto-detected. Global options work with every command:

- `-d, --device /dev/hidrawX` picks a device when several are connected
- `-j, --json` prints JSON instead of text

Per-profile settings apply to the active profile. Commands that take `-p N` (`button`, `button-combine`, `bhop`, `sensor-position`, `dynamic-dpi`, `profile name`, `profile reset` and `dpi stages|xy|colors|indicator`) can change another one.

### Graphical window

```
wl-mouse gui
```

A GTK4/libadwaita window built into the same binary, using the same code as the CLI. The sidebar shows only the pages your model supports: Overview, Performance, Buttons, Macros, Lighting, Profiles, Advanced sensor, Dongle screen and Firmware. Changes are staged until you press **Apply** (or **Discard**). The header switches the active profile and, when several are connected, the device. Presses of the DPI or profile buttons on the mouse show up live. Firmware updates are only planned in the window ("Check for updates"); to install, run `wl-mouse update`. F5 or Ctrl+R reloads the settings from the mouse and Ctrl+S applies staged changes.

The window follows the libadwaita light/dark style. libadwaita ignores GTK themes set through `GTK_THEME`, so `wl-mouse gui` clears that variable at startup to avoid broken styling.

`WL_MOUSE_GUI_PAGE` opens a specific page at startup: `overview`, `performance`, `buttons`, `macros`, `lighting`, `profiles`, `sensor`, `screen` or `firmware` (e.g. `WL_MOUSE_GUI_PAGE=macros wl-mouse gui`). Unknown names fall back to the first page.

**Demo mode**: set `WL_MOUSE_DEMO` to run the window (or any CLI command) against a simulated mouse without touching hardware, e.g. `WL_MOUSE_DEMO=1 wl-mouse gui`. `1` or an empty value simulates a BEAST X V2 on its 8K dongle; any other value picks the model whose name matches or contains it (`WL_MOUSE_DEMO="MINI PRO"`, `WL_MOUSE_DEMO=HUAN`), and a `:wired` suffix connects it by cable (`WL_MOUSE_DEMO="BEAST X:wired"`). Unknown names fall back to the BEAST X V2, and `0` turns demo mode off. The simulated mouse is the only device listed (its path is `demo`) and changes are kept in memory until the program exits. Commands the chosen model does not support are rejected as on a real mouse. Firmware updates and update checks, image uploads, pairing a mouse with a dongle and `watch` are not available in demo mode.

### Device and profiles

```
wl-mouse list
wl-mouse info
wl-mouse profile
wl-mouse profile -i 2
wl-mouse profile set 2
wl-mouse profile name "Valorant"
wl-mouse profile name -p 2 ""
wl-mouse profile reset -p 2 -y
wl-mouse reset -y
```

`reset` is a factory reset of the whole device; `profile reset` resets one profile.

### DPI

```
wl-mouse dpi
wl-mouse dpi set 1600
wl-mouse dpi set 800 -s 1
wl-mouse dpi set 1600 -s 2 --y-dpi 1200
wl-mouse dpi active 3
wl-mouse dpi stages
wl-mouse dpi stages 4
wl-mouse dpi xy on
wl-mouse dpi colors ff0000 00ff00 0000ff
wl-mouse dpi indicator on
```

`dpi set` without `-s` changes the active stage. `--y-dpi` needs `dpi xy on` on models that support separate X/Y.

### Sensor and performance

```
wl-mouse polling-rate
wl-mouse polling-rate 8000
wl-mouse lod
wl-mouse lod 1
wl-mouse lod 0.9 --precise
wl-mouse debounce 4
wl-mouse angle-snap on
wl-mouse angle-tune -5
wl-mouse motion-sync off
wl-mouse ripple-control on
wl-mouse high-speed on
wl-mouse turbo on
wl-mouse sleep-time 5
wl-mouse sleep-time 0
```

Available polling rates depend on model and connection. `--precise` LOD (0.7-1.7 mm) is for HUAN M and BEAST X V2. Turbo needs high-speed mode.

### BEAST X V2 sensor features

```
wl-mouse bhop
wl-mouse bhop both --window 100
wl-mouse bhop off
wl-mouse sensor-position --x 2 --y -1
wl-mouse sensor-position --reset
wl-mouse dynamic-dpi
wl-mouse dynamic-dpi on --point 0:1.0 --point 40:1.2 --point 120:1.6
wl-mouse dynamic-dpi --reset
wl-mouse dynamic-dpi preview on
```

BHop direction is `off|both|up|down`, window 0-1000 ms in steps of 10. Sensor position is -5..5 on each axis. Dynamic DPI takes 1-5 `SPEED:RATIO` points with speed 0-250 strictly increasing and ratio 0.10-8.00. `preview on` makes the mouse report its current speed and DPI ratio, which `wl-mouse watch` prints; it does not change the curve.

### Buttons

```
wl-mouse button
wl-mouse button set back key:ctrl+c
wl-mouse button set forward media:play-pause
wl-mouse button set middle dpi-lock:400
wl-mouse button set back macro:1:times=3
wl-mouse button set forward macro:2:hold
wl-mouse button set dongle-top polling-cycle
wl-mouse button reset back
wl-mouse button reset --all -p 2
```

Buttons: `left right middle back forward`, plus `dongle-top dongle-middle dongle-bottom` on YING and SWORD X over the 8K dongle.

Actions: `left right middle back forward button6 button7 button8 scroll-up scroll-down disable double-click dpi-up dpi-down dpi-cycle dpi-cycle-down dpi-lock:<dpi>[x<dpi_y>] profile-up profile-down profile-cycle profile-cycle-down polling-cycle lod-cycle media:<name> key:[ctrl+][shift+][alt+][win+]<key> macro:<1-4>[:times=N|:hold|:toggle]`.

The tool refuses a change that leaves no button on left click unless `--force` is given.

### Macros

```
wl-mouse macro list
wl-mouse macro set 1 --name "copy" +lctrl +c 20ms -c -lctrl
wl-mouse macro set 2 +mouse:left 30ms -mouse:left wheel:down
wl-mouse macro show 1
wl-mouse macro rename 1 "copy fast"
wl-mouse macro delete 2
```

Events: `+key`/`-key` (key down/up, modifiers like `lctrl`), `+mouse:left`/`-mouse:left`, `wheel:up|wheel:down`, `press:<key>` (down then up), `<N>ms` or `<N>s` delays. `macro show` prints the same syntax. There are 4 macro slots and names are up to 25 characters. Deleting a macro also resets the buttons bound to it. On mice whose firmware has no macro support the command fails with "this mouse's firmware does not support macros".

### Lighting and button combinations

```
wl-mouse light
wl-mouse light --effect static --color ff8800 --brightness 60
wl-mouse light --effect wave --speed 4
wl-mouse light --effect off
wl-mouse button-combine off
```

Effects are `off spectrum wave static breath battery` (the effects on offer depend on the model). Lighting is only available on models and connections that support it.

### Dongle screen (HUAN, HUAN M, BEAST X V2)

```
wl-mouse screen
wl-mouse screen off
wl-mouse screen default mouse
wl-mouse screen touch-link on
wl-mouse screen mic off
wl-mouse screen upload picture.png
wl-mouse screen clear-images -y
```

`default` is `mouse|usb|media` on the BEAST X V2; on HUAN/HUAN M it is `on|off` and controls the parameter display. `touch-link` is BEAST X V2 only, `mic` is HUAN/HUAN M only. Uploaded images must already have the screen's size: 320x170 PNG, JPEG or GIF on the BEAST X V2; 360x360 BMP, PPM or raw RGB565, or 224x224 GIF, on HUAN/HUAN M.

### Pairing

```
wl-mouse pair
wl-mouse pair --mouse /dev/hidraw3 --dongle /dev/hidraw7
wl-mouse pair --switch-dongle-type 1k
```

Connect both the mouse and the dongle by USB. `pair` shows its plan and asks for confirmation (`-y` skips it). `--switch-dongle-type 8k|1k|1k-alt` tells the mouse which dongle type it should talk to.

### Events

```
wl-mouse watch
wl-mouse watch --count 10 --timeout 30
wl-mouse --json watch
```

Prints DPI, profile, battery, link, LOD, polling-rate and other changes made on the mouse itself. With `--json` it prints one JSON object per line.

### Wrap a game

```
wl-mouse wrap --turbo -- some-game
wl-mouse wrap --dpi 800 --rate 8000 --lod 1 -- %command%
wl-mouse wrap --focus --high-speed -- some-game
wl-mouse restore
wl-mouse restore --snapshot $XDG_RUNTIME_DIR/wl-mouse/update-snapshot-<pid>.json
```

`wrap` changes settings on the profile active at start, runs the command and restores the old settings when it exits. With no options it sets the highest polling rate the connection supports. It exits with the command's exit code. If the mouse is off or more than one is connected, the command still runs and the settings are left unchanged.

- The original values are written to a state file in `$XDG_RUNTIME_DIR/wl-mouse/` before anything is changed.
- Restore also runs on Ctrl-C, SIGTERM, SIGHUP (Steam "Stop") and panics. SIGTERM and SIGHUP are passed on to the command.
- Overlapping wraps share the state file: the last wrap to exit restores.
- If a wrap was killed hard, the next `wrap` restores the stale state first. `wl-mouse restore` does it by hand.
- `--focus` (Hyprland) applies the settings only while a window of the command's process tree has focus.

`restore --snapshot <file>` also accepts the snapshot that `update` writes; `<pid>` in its name is the USB product ID (e.g. `a869`).

### Firmware update

```
wl-mouse update --dry-run
wl-mouse update
wl-mouse update --force
wl-mouse update --force --allow-downgrade
```

Connect the mouse or dongle by USB cable. Firmware is downloaded over HTTPS from gm.wlmouse.gg. The update only runs when the new version is newer; `--force` reflashes or downgrades, and a downgrade asks again unless `--allow-downgrade` is given. `--dry-run` downloads and checks the firmware and prints the plan without writing anything.

Safety:

- The SHA-256 of each known firmware file is built into the tool. Unknown files are refused unless `--allow-unknown-firmware` is given.
- When updating a mouse, your settings are saved to `$XDG_RUNTIME_DIR/wl-mouse/update-snapshot-<pid>.json` before erasing and restored afterwards. If restoring fails, the path is printed; apply it with `wl-mouse restore --snapshot <file>`.
- If an update is interrupted, the device stays in bootloader mode. Run `wl-mouse update` again: it detects the bootloader and resumes the flash.
- The BEAST X V2 dongle also has a screen chip that updates over a separate 512-byte HID interface. That path is untested on hardware, so it only runs with `--experimental-512`.

### JSON

`--json` works with every command except `gui` and `wrap`. Field names are snake_case and stay stable between releases, for example:

- `list`: `name`, `pid`, `path`
- `info`: `firmware`, `battery_percent` (at most 99 while charging), `charging`, `active_profile`
- `profile`: `polling_rate_hz`, `dpi_stages`, `lod_mm`, `debounce_ms`, `sleep_time_seconds`

## Permissions

On Linux you need read/write access to the hidraw device. Install the udev rule shipped in `udev/` (also attached to each release):

```
sudo install -Dm644 udev/70-wl-mouse.rules /etc/udev/rules.d/70-wl-mouse.rules
sudo udevadm control --reload && sudo udevadm trigger -s hidraw
```

The rule grants access to the user logged in at the seat (`uaccess`). On NixOS use the module above or `services.udev.packages = [ wl-mouse.packages.${pkgs.stdenv.hostPlatform.system}.default ];`.

Without logind (or for SSH sessions), replace `TAG+="uaccess"` with `GROUP="plugdev", MODE="0660"` and add yourself to `plugdev`. Do not use `MODE="0666"`: it lets every user and process on the machine write to the mouse, including its firmware.

## License

AGPL-3.0-or-later
