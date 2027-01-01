<div align="center">

<img src="media/banner.webp" width="100%" alt="isle, a calm tiling desktop for Windows 11: a violet black hole turns beside the name, a pixel owl sits on the last letter">

<br>

[![Total downloads](https://img.shields.io/github/downloads/imorionoriginal/isle/total?style=for-the-badge&label=total%20downloads&labelColor=0a090e&color=a57cff)](https://github.com/imorionoriginal/isle/releases)
[![Version](https://img.shields.io/github/v/release/imorionoriginal/isle?style=for-the-badge&label=version&labelColor=0a090e&color=6e48b7)](https://github.com/imorionoriginal/isle/releases/latest)
[![Stars](https://img.shields.io/github/stars/imorionoriginal/isle?style=for-the-badge&label=stars&labelColor=0a090e&color=6e48b7)](https://github.com/imorionoriginal/isle/stargazers)
<br>
![Windows 11](https://img.shields.io/badge/Windows-11-50318b?style=for-the-badge&labelColor=0a090e)
![Written in Rust](https://img.shields.io/badge/desktop-Rust-50318b?style=for-the-badge&labelColor=0a090e&logo=rust&logoColor=white)
[![MIT licence](https://img.shields.io/badge/licence-MIT-50318b?style=for-the-badge&labelColor=0a090e)](LICENSE)

<br>

<a href="https://github.com/imorionoriginal/isle/releases/latest/download/Isle.zip"><img src="media/button.png" width="340" alt="Download Isle for Windows 11"></a>

<br>

**An Arch Linux + Hyprland style desktop for Windows 11, with the keybinds and the tiling.**<br>
Windows arrange themselves, everything has a shortcut, and Explorer keeps running underneath.

<br>

<img src="media/tour.webp" width="100%" alt="A tour: terminals open side by side, one moves, search opens the settings, the quick panel, a click turns everything gold, a new wallpaper, and on to the next workspace">

<sub>Drawn by Isle's own code. Only the text in the terminals is staged.</sub>

<br><br>

<img src="media/numbers.png" width="100%" alt="10 workspaces, 27 wallpapers of which 20 are live, 8 themes and yours, 0 telemetry">

</div>

<br>

## Everything in its place

<table>
<tr>
<td width="50%"><img src="media/terminal.png" alt="Two terminals side by side, one with a turning black hole, one with fastfetch"><br><b>Tiling</b><br>Every new window splits the space. Ten workspaces, a scratchpad, floating and fullscreen windows, and the mouse works too.</td>
<td width="50%"><img src="media/search.png" alt="Search: the typed word stands over a line of light, the best result is large"><br><b>Search</b><br>Apps, open windows, sums and the web. A light follows what you type. <code>Super+Tab</code></td>
</tr>
<tr>
<td width="50%"><img src="media/panel.png" alt="The quick panel with a small sky, volume, switches and music"><br><b>Quick panel</b><br>The sun or the moon on its real way, above volume, switches and music. <code>Super+N</code></td>
<td width="50%"><img src="media/wallpapers.png" alt="The wallpaper picker with slanted cards"><br><b>Wallpapers</b><br>Put an <code>.mp4</code> beside a picture of the same name and it comes alive. <code>Ctrl+Super+T</code></td>
</tr>
</table>

## One colour changes everything

<img src="media/themes.png" width="100%" alt="The same desktop in the eight themes Isle, Kintsugi, Ember, Tide, Moss, Rose, Mono and Paper">

Bar, panels, terminal, window borders, the owl, even the black hole. Settings > **Theme** has eight themes, sliders for colour, corners and glass, and a field for every single colour and the font.

- **Copy** puts your theme on the clipboard as text. Whoever gets it copies it and presses **Paste**.
- **Save** writes it into `%APPDATA%\Isle\themes`. Every `.toml` file in that folder appears in the list.
- `isle do "theme Kintsugi"` switches from a script; `theme Kintsugi` also works as the action of a shortcut under `[keys]` in `config.toml`.

<details>
<summary><b>Write your own theme file</b></summary>
<br>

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

</details>

Made one that others should have? Put the file into [`themes`](themes) and open a pull request.

## Shortcuts

| Keys | |
| --- | --- |
| `Super+Enter` | Terminal |
| `Super+Tab`, or a tap on `Super` | Search |
| `Super+1` … `0`, `Super+wheel` | Workspaces |
| `Super+Shift+wheel` | Take the window along |
| `Super+arrows`, `Super+Shift+arrows` | Focus, move the window |
| `Super+Q`, `Super+F`, `Super+D` | Close, fullscreen, maximize |
| `Super+Alt+Space`, `Super+S` | Floating window, scratchpad |
| `Super+N`, `Super+I`, `Super+A` | Quick panel, settings, Claude panel |
| `Super+Escape` | Power menu |
| `Super+F1` | The whole list |

Hold `Super` and drag with the left or right mouse button to move or resize. Every shortcut can be changed in the settings.

## A terminal of its own

- Tabs for PowerShell, Command Prompt and, when installed, Git Bash and Linux (WSL). `Ctrl+Shift+T` new, `Ctrl+Shift+W` close, `Ctrl+Tab` next.
- PowerShell edits like fish: grey suggestions (`Right` takes all, `Ctrl+Right` a word), a `Tab` menu, and `Up` searches what is already typed.
- `fastfetch` and `ai` are built in. `ai` needs Claude Code or Antigravity on this PC. Its menus are in Turkish, its answers in your language.
- The greeting, `fastfetch` and `ai` use your Windows user name. Settings > Terminal > **Name** changes it.
- Scripts run under the RemoteSigned policy in these tabs only.

## Install

1. [Download Isle.zip](https://github.com/imorionoriginal/isle/releases/latest/download/Isle.zip) (321 MB, most of it live wallpapers) and unpack it anywhere, for example to `C:\Isle`.
2. Start `isle.exe`.
3. Press `Super+F1` for the shortcuts, `Super+I` for the settings.

Nothing in Windows is replaced: Explorer keeps running, only its taskbar is hidden. Settings > System > **Start with Windows** makes Isle permanent. The power menu > **Quit Isle** or `Ctrl+Super+Shift+Q` gives Windows back as it was, and if Isle ever crashes, a small helper process does the same.

> [!NOTE]
> `isle.exe` is not signed, so SmartScreen may warn on the first start. Isle also listens to the keyboard for its shortcuts, which some antivirus programs report. The whole source is here, you can [build it yourself](#build-it-yourself), and each release lists its SHA-256 checksum.

## Questions

<details>
<summary><b>What goes online?</b></summary>
<br>

- The weather comes from wttr.in; it gets the city from the settings, or finds one from your IP address.
- Lyrics come from lrclib.net; it gets the title and artist of the playing song. Settings > Bar and dock > **Lyrics** turns this off.
- `ai` and the Claude panel use the account of the Claude Code or Antigravity you installed.

There is no telemetry.
</details>

<details>
<summary><b>Where are my settings?</b></summary>
<br>

`%APPDATA%\Isle\config.toml` has all of them; the settings window edits the same file. `isle.log` beside it is the log. Wallpapers come from the `wallpapers` folder beside the program, or from any folder you choose.
</details>

<details>
<summary><b>How do I reach background apps?</b></summary>
<br>

The arrow on the right of the bar lists them. Click opens, right click shows the app's menu, and the pin (or a middle click) keeps an icon on the bar.
</details>

<details>
<summary><b>What does not work?</b></summary>
<br>

- Programs running as administrator can only be moved when Isle runs as administrator too.
- A live wallpaper covers the desktop icons.
- There is no brightness control, and no suggestions in the Command Prompt tab.
- `Ctrl+Alt+Del` belongs to Windows; `Super+Escape` opens the power menu.
</details>

<details>
<summary><b>Can scripts use it?</b></summary>
<br>

`isle do "workspace 3"` runs any action. `ISLE_STATS=1` writes the frame timing of every animation to the log.
</details>

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with C++.

```
git clone https://github.com/imorionoriginal/isle
cd isle
cargo build --release
```

On Linux, `cargo xwin build --release --target x86_64-pc-windows-msvc` does the same. `cargo test --lib` runs the tests, and `cargo run --release --example preview -- <wallpaper> <folder> [theme]` draws search, the quick panel and the settings into pictures. `cargo test --release --test switching` hurries real windows, slow ones too, over a desktop that nobody sees. The pictures on this page come from `examples/showcase.rs`.

The wallpapers and the Python for `ai` are not in this repository; they come with the download.

<br>

<div align="center">

<img src="media/owl.webp" width="420" alt="The pixel owl waves with one wing">

**The owl** lives beside the clock. It dances to your music, gets sleepy with your battery, and says good night.

<br>

<sub>[MIT licence](LICENSE). Fonts and other parts by others are listed in [THIRD_PARTY.md](THIRD_PARTY.md).<br>Arch Linux is a trademark of the Arch Linux project. Isle is not connected to or endorsed by it, Hyprland or Microsoft.</sub>

</div>
