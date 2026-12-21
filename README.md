<div align="center">

<img src="assets/brand/norbanner-mod-readme.png" alt="NorBannerMod logo" width="128">

### NorBannerMod — a custom fork of Norbanner for Windows

  A Caelestia-style desktop shell for Windows with an enhanced, pinned,
  draggable lyrics island and independent fork updates.

  [English](README.md) · [Español](README.es.md) · [Français](README.fr.md)

  <a href="README.es.md"><img src="https://img.shields.io/badge/🇪🇸_Leer_en_Español-README.es.md-D01018?style=for-the-badge" alt="Leer en Español"></a>
  <a href="https://github.com/13felixlopez/NorBannerMod/releases/latest"><img src="https://img.shields.io/badge/Descargar_última_versión-Releases-1C1C1E?style=for-the-badge" alt="Latest Release"></a>

</div>

![Norbanner on Windows: the bar on the left, and on its own desktop a clock, live lyrics and a music widget](assets/screenshots/norbanner-desktop.jpg)

**NorBannerMod** is a personal fork of **[Norbanner](https://github.com/NobodyNot543/Norbanner)**
(originally created by **[NobodyNot543](https://github.com/NobodyNot543)** under the MIT License).
Special thanks to the original creator and contributors for building such a clean, fast Rust shell for Windows.

## What's new in NorBannerMod

- **Pinned lyrics island (*Pin lyrics island*).** New option in *Settings → Panels → Music & lyrics* (available in all 8 languages) that keeps the synced lyrics island visible above regular windows and automatically hides it whenever a full-screen app is active.
- **Draggable anywhere.** A subtle six-dot drag grip lets you move the floating lyrics island freely anywhere on screen, remembering its position across sessions.
- **Built-in playback controls.** Previous, play/pause, and next buttons directly in the lyrics island header with clear high-contrast fills so they remain easy to spot over any background.
- **Collapsible compact mode.** One-click button to collapse the lyrics island into a compact pill (with the animated wave and playback controls) and expand it back anytime.
- **Independent fork updater.** Automatic update checks and signed releases point exclusively to [`13felixlopez/NorBannerMod`](https://github.com/13felixlopez/NorBannerMod) with its own signing key, so custom improvements are never overwritten.

Norbanner brings the look and feel of [Caelestia](https://github.com/caelestia-dots/shell),
the Quickshell shell for Hyprland, to Windows 10 and 11. It is written in Rust on
Direct3D, Direct2D and DirectComposition; it shares
Caelestia's design, not its code.

## Features

- **One continuous surface.** A thin frame surrounds every monitor, with the
  bar on the left. Drawers are part of the same shape: they melt out of the
  frame with Material 3 expressive motion instead of popping up as windows.
  Maximized windows stay inside the frame.
- **Bar.** Logo (opens the launcher), virtual desktops as workspaces with an
  animated indicator and the apps on each one, the active window, hidden tray
  icons, a vertical clock, network/Bluetooth/battery/Caps Lock status and a
  power button. Battery opens a popout with charge, charging and Energy Saver
  state. Scroll on the bar to switch desktops, change the volume (top half)
  or brightness (bottom half).
- **Dashboard** (hover the top edge): everything in one view — you and your
  uptime, the weather now (its summary opens the full forecast with a click),
  a large clock, the month, CPU/memory/disk meters, what is playing with
  controls and a progress arc around the cover. The full weather view has
  animated conditions, temperature, feels-like, humidity, wind, chance of
  rain, sunrise and sunset, the next hours and a seven-day forecast. The bar
  can also show the temperature (Settings → Bar → Items → Weather); a click
  on it opens that view.
- **Launcher** (tap the Windows key, or click the logo): fuzzy search over the
  Start menu's apps with their icons; type `>` for commands — calculator,
  wallpaper switcher, colour scheme variant, light/dark, lock, sign out,
  sleep, restart, shut down. Arithmetic shows its result as you type.
- **Pinned apps.** Right-click an app on the bar to pin it; pinned and
  running apps share one strip.
- **Background apps bubble.** The tray's hidden icons in a small bubble,
  icons only, with a right-click menu to open an app, show it in its folder
  or close it.
- **Control centre** (your picture in the bar, by hovering or clicking):
  Wi-Fi, what plays, brightness and volume, screen capture, mute, Bluetooth,
  settings, a timer, and lock, sleep, restart, shut down and sign out, with
  keyboard navigation. The bar itself only keeps the battery.
- **Volume and brightness sliders** on the right edge when the level changes
  or when you hover there. Brightness works on external monitors over DDC/CI.
- **Material You.** The whole shell is coloured from the wallpaper (or
  Windows' accent colour, or a colour you pick), in nine scheme variants,
  dark or light, and recolours when the wallpaper changes.
- **Settings app** styled after Caelestia's Nexus, in eight languages, with a
  live preview of the colours. Changes apply immediately; `shell.json` can
  also be edited by hand.
- **Scriptable:** `norbanner shell drawers toggle launcher`, `norbanner shell scheme
  variant vibrant`, `norbanner shell wallpaper set <file>`… (see
  [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#ipc)).
- A watchdog restores the Windows taskbar and work area if the shell exits
  unexpectedly.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how it works and which
Caelestia modules are done and planned.

## Its own desktop

Norbanner can replace Windows' desktop with its own, drawn on the GPU just in
front of the wallpaper. Turn it on in Settings → *Desktop*.

- **Your icons, synced.** The Desktop folder's files and shortcuts with their
  real icons, starting from the layout Windows already had. Select several
  with a drag or Ctrl and move them together; the cells under the pointer
  glow as you drag.
- **Modern menus.** A right-click menu drawn by Norbanner that still carries
  Windows' own commands (Open with, Send to, Git, Properties…), for one item or
  many.
- **Categories.** Optional boxes that sort the icons by kind (apps, folders,
  documents, images…) and can be moved and resized from their corner; or keep
  a free layout and sort by name or kind. Big boxes stop at the screen and
  scroll their rows with the wheel; each box's menu can lock it in place,
  make it roll up to its title until hovered, or pick its surface (glass,
  liquid, frosted, dark, solid, none).
- **Glass and colours from the screen.** With *Sample the screen for colours*
  on (Settings → Panels → Desktop), the glass lens and theme colours follow
  what is actually on screen—including Wallpaper Engine—and sampling pauses
  while a full-screen app is in front.
- **Widgets.** Clock (digital, analog, stacked), music (crystal, wave,
  vinyl, poster, pill, with shuffle, repeat and the cover's colours),
  lyrics, calendar, notes, system meters and your Claude Code usage (read
  locally from `~/.claude`, nothing is sent).
- **Beautiful lyrics.** Synced lyrics that glide like Apple Music: each word
  fills with light as it is sung, the lines around blur, three dots breathe
  through pauses. Also in the island and six more styles (karaoke, pop, wave,
  neon, typewriter, lines).
- **An editor.** Click *Edit desktop* and each widget gets an inspector:
  style, colour (the theme's or your own), background (glass, liquid glass,
  solid or none), 3D tilt shown live, font (picked from every installed
  family, with a live preview in Settings), parts to show, original size,
  remove.
- **Readable everywhere.** Widgets over the bare wallpaper pick light or dark
  text from what is behind them.
- **Desktop themes.** Seven presets in Settings (Minimal, Neon, Editorial,
  Zen, Retro, Cyber, Studio) that lay out and style the widgets in one click.
  Folders can take the theme's colours.
- **Settings.** A modern window with quick actions and a Ctrl+K search that
  jumps straight to any option, neon-frame controls (rhythm, width, height,
  beat expansion, brightness) and a dedicated Performance page.

## Screenshots

<table>
<tr>
<td width="50%" valign="top"><img src="assets/screenshots/launcher.jpg" alt="Launcher: pinned apps and categories"><br><sub>Launcher: pinned apps and categories</sub></td>
<td width="50%" valign="top"><img src="assets/screenshots/dashboard.jpg" alt="Dashboard: clock, calendar, resources and the song"><br><sub>Dashboard: clock, calendar, resources and the song</sub></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="assets/screenshots/desktop-editor.jpg" alt="Desktop editor with the widget inspector"><br><sub>Desktop editor with the widget inspector</sub></td>
<td width="50%" valign="top"><img src="assets/screenshots/desktop-menu.jpg" alt="Desktop menu with Windows' own commands"><br><sub>Desktop menu with Windows' own commands</sub></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="assets/screenshots/settings-style.png" alt="Settings: wallpaper and colours"><br><sub>Settings: wallpaper and colours</sub></td>
<td width="50%" valign="top"><img src="assets/screenshots/settings-desktop.png" alt="Settings: the desktop"><br><sub>Settings: the desktop</sub></td>
</tr>
</table>

## Install

**[Download Norbanner-Setup.exe (NorBannerMod)](https://github.com/13felixlopez/NorBannerMod/releases/latest/download/Norbanner-Setup.exe)**
(Windows 10 version 1903 or later, or Windows 11; 64-bit). It installs for
your user only, without administrator rights. SmartScreen may not recognise
it yet: choose **More info → Run anyway**.

## Build and run

Prerequisites: Rust with the MSVC toolchain and the Visual Studio C++ Build
Tools, Node.js and pnpm.

```powershell
cargo run -p norbanner                 # the shell
cargo run -p norbanner -- --restore    # bring the taskbar and work area back by hand
```

To try it without hiding your taskbar, point it at a test configuration:

```powershell
'{ "general": { "replaceTaskbar": false, "reserveSpace": false } }' > $env:TEMP\shell.json
$env:NORBANNER_CONFIG = "$env:TEMP\shell.json"; cargo run -p norbanner
```

Settings:

```powershell
cd apps\settings
pnpm install
pnpm tauri dev
```

Tests and checks (as CI runs them):

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd apps\settings; pnpm test; pnpm build
```

## Project layout

| Path | Purpose |
|---|---|
| `apps/shell` | The shell (`norbanner.exe`) |
| `apps/settings` | Tauri settings app (`norbanner-settings.exe`) |
| `crates/norbanner-core` | Platform-independent motion, geometry, distance field, search |
| `crates/norbanner-theme` | Material You colour schemes |
| `crates/norbanner-config` | `shell.json` schema and persistence |
| `crates/norbanner-shell` | Windows services |
| `assets/fonts` | Rubik, a Material Symbols Rounded subset (`scripts/subset-icons.py`) and Faith Collapsing |
| `assets/models` | U²-Net's light version, which finds the wallpaper's subject for the depth clock |
| `norbanner` | Website |

## Privacy

Norbanner collects no data and has no telemetry. It makes three optional
network request paths:

- Settings asks GitHub Releases for a newer version when it opens (turn it
  off in Settings → General → *Check for updates*).
- With the lyrics island on (off by default; the note button in the
  dashboard's media card), the playing song's title, artist, album and
  length are sent to [lrclib.net](https://lrclib.net) and to Better Lyrics'
  [Unison](https://betterlyrics.org) and
  [Better Lyrics API](https://github.com/better-lyrics/api) to find its
  synced lyrics, word by word when one of them has them.
- The weather panel makes an IP-based location request to `ipapi.co` and
  asks Open-Meteo for the current conditions and forecast. It runs while the
  dashboard (which shows the weather summary) or the bar's weather item (off
  by default) is open.

## Credits & Acknowledgments

A huge thank-you to **[NobodyNot543](https://github.com/NobodyNot543)** and all
contributors of the original **[Norbanner](https://github.com/NobodyNot543/Norbanner)**
project (MIT License), which makes this fork possible.

Norbanner itself was built from two open-source projects:

- **[Muelle](https://github.com/crafter-station/Muelle)** by Crafter Station
  and contributors (MIT): the Windows code base Norbanner started from.
- **[Caelestia](https://github.com/caelestia-dots/shell)** by soramane and
  contributors: the design Norbanner follows.

Fonts: [Rubik](https://fonts.google.com/specimen/Rubik)
(OFL), [Material Symbols](https://fonts.google.com/icons) (Apache 2.0) and
Faith Collapsing by nihilschiz (free, not for sale; its terms are in
`assets/fonts/FaithCollapsing-READ-ME.txt`).
Colour science: [material-colors](https://crates.io/crates/material-colors)
(MIT/Apache 2.0).

Depth clock: [U²-Net](https://github.com/xuebinqin/U-2-Net) (Apache 2.0),
run on the computer itself.

## License

[MIT](LICENSE)
