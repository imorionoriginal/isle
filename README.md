# Isle

An Arch Linux + Hyprland style desktop for Windows 11, with the keybinds and the tiling.

One calm, native program written in Rust: tiling windows, 10 workspaces, bar, dock, search,
quick panel, power menu, live wallpapers, its own terminal and settings, and themes you can
make and share.

## Install

Download `Isle` from [Releases](https://github.com/imorionoriginal/isle/releases) and unpack it.

1. Put the `Isle` folder anywhere, for example `C:\Isle`.
2. Start `isle.exe`. Settings > System > **Start with Windows** makes it permanent.
3. `Super+F1` lists the shortcuts. The power menu (`Super+Escape`) > **Quit Isle** or `Ctrl+Super+Shift+Q` quits and gives Windows back as it was.

`isle.exe` is not signed, so SmartScreen may warn on the first start. Isle also listens to the
keyboard for its shortcuts, which some antivirus programs report. The whole source is here.

Nothing in Windows is replaced: Explorer keeps running, only its taskbar is hidden. If Isle
ever crashes, a small helper process brings the taskbar and all windows back.

## Files

`%APPDATA%\Isle\config.toml` has all settings (Settings edits the same file), `isle.log` the log.
Wallpapers come from the `wallpapers` folder beside the program. A picture with an `.mp4`
of the same name is a live wallpaper.

## Search and quick panel

- `Super+Tab` (or a tap on `Super`) opens search. Empty, it shows the open windows; then type an app,
  a window or a sum. `>` in front runs a command, the last row searches the web.
- `Super+N` opens the quick panel: the sun or moon on its way, volume, switches and music.

## Themes

Settings > **Theme** has eight themes, sliders for colour, corners and glass, and a field for
every single colour and the font. Changes show at once, in the bar, the panels, the terminal,
the window borders, the owl and the black hole.

- **Copy** puts your theme on the clipboard as text. Whoever gets it copies it and presses **Paste**.
- **Save** writes it into `%APPDATA%\Isle\themes`. Every `.toml` file in that folder appears in the list.
- `isle do "theme Kintsugi"` switches from a script; `theme Kintsugi` also works as the action of a
  shortcut under `[keys]` in `config.toml`.

One line is enough for a theme. What is missing is worked out from the rest:

```toml
name = "Lagoon"
accent = "#2fa8a0"
```

Everything a theme can set:

```toml
name = "Lagoon"
author = "you"
background = "#0a1011"      # a bright one makes a light theme
text = "#dfe9e8"
muted = "#b9c6c5"
accent = "#2fa8a0"
light = "#7fdcd3"           # carets, chosen rows, lit switches
bright = "#dcfffb"
alert = "#ffb4ab"
border_active = "#3a5a58"
border_inactive = "#182223"
font = ""                   # an installed font, empty for Google Sans Flex
glass = 0.66                # 0 clear, 1 solid
corners = 1.0               # 0 square, up to 2

[terminal]
text = "#dfe9e8"
colors = []                 # 16: black red green yellow blue magenta cyan white, then the bright ones
```

Made one that others should have? Put the file into [`themes`](themes) and open a pull request.

## Terminal

- Tabs for PowerShell, Command Prompt and, when installed, Git Bash and Linux (WSL). The arrow
  beside `+` lists them. `Ctrl+Shift+T` new, `Ctrl+Shift+W` close, `Ctrl+Tab` next.
- PowerShell edits like fish: grey suggestions (`Right` takes all, `Ctrl+Right` a word), `Tab` menu,
  `Up` searches what is already typed.
- `fastfetch` and `ai` (Genesis) are built in. `ai` needs Claude Code or Antigravity on this PC;
  it lives in the `ai` folder beside the program, with its own small Python.
- The greeting, `fastfetch` and `ai` use your Windows user name. Settings > Terminal > **Name** changes it.
- `ai` speaks Turkish in its menus and answers in your language.
- Scripts run under the RemoteSigned policy in these tabs only.

## Background apps

The arrow on the right of the bar lists them. Click opens, right click shows the app's menu,
the pin (or a middle click) keeps an icon on the bar.

## What goes online

- The weather comes from wttr.in; it gets the city from the settings, or finds one from your IP address.
- Lyrics come from lrclib.net; it gets the title and artist of the playing song. Settings > Bar and dock > **Lyrics** turns this off.
- `ai` and the Claude panel use the account of the Claude Code or Antigravity you installed.

Isle has no telemetry.

## Good to know

- Programs running as administrator can only be moved when Isle runs as administrator too.
- `Ctrl+Alt+Del` belongs to Windows; `Super+Escape` opens the power menu.
- `isle do "workspace 3"` runs any action from a script.
- `ISLE_STATS=1` writes the frame timing of every animation to the log.

## Build

    cargo build --release                                           # Windows, needs the C++ Build Tools
    cargo xwin build --release --target x86_64-pc-windows-msvc      # Linux
    cargo test --lib

`cargo run --release --example preview -- <wallpaper> <folder> [theme]` draws search, the quick panel
and the settings into pictures, without touching the desktop. The theme is a name or a file.

The wallpapers and the Python for `ai` are not in this repository, only in the download.

## Licence

[MIT](LICENSE). Fonts and other parts by others are listed in [THIRD_PARTY.md](THIRD_PARTY.md).
