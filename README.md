<div align="center">

<img src="assets/icon.svg" alt="CommandEasel logo" width="112" height="112">

# CommandEasel

**A fast, native command palette for Windows.**<br>
Press Alt+Space and type what you want. There are no prefixes to learn.

[![GitHub stars](https://img.shields.io/github/stars/KonyAHS/commandeasel?style=flat&logo=github&color=1f5fd0)](https://github.com/KonyAHS/commandeasel/stargazers)
[![Release](https://img.shields.io/github/v/release/KonyAHS/commandeasel?color=1f5fd0)](https://github.com/KonyAHS/commandeasel/releases/latest)
[![Build](https://github.com/KonyAHS/commandeasel/actions/workflows/build.yml/badge.svg?branch=master)](https://github.com/KonyAHS/commandeasel/actions/workflows/build.yml)
[![Platform](https://img.shields.io/badge/platform-Windows_11-d9782d)](#quick-start)
[![Rust](https://img.shields.io/badge/made_with-Rust-d9782d?logo=rust&logoColor=white)](docs/development.md)

[Quick start](#quick-start) · [Features](#features) · [What to type](#what-to-type) · [Performance](#performance) · [Screenshots](#screenshots) · [Guide](docs/guide.md)

<img src="docs/screenshots/demo.webp" alt="Typing into CommandEasel: a currency conversion, a misspelled settings page, a time zone and a timer" width="900">

</div>

## Features

- **Apps, windows and settings**: open programs, switch to a window, or jump straight to any of 154 Windows settings pages and classic tools. Typos are fine.
- **Answers as you type**: currencies, units, heights, time zones and sums, in your own currency and time zone.
- **Files**: instant results from [Everything](https://www.voidtools.com), with programs listed first.
- **Clipboard history**: search everything Windows remembers, including the text inside copied pictures.
- **Japanese dictionary**: type `可愛い` or `あどけ` to see what it means.
- **Timers**: `10 min pasta` rings even if CommandEasel is closed.
- **Wrong keyboard language**: `يهسؤخقي` still finds Discord, for any layout Windows has installed.
- **Small and native**: a 180 KB download that keeps about 9 MB of memory reserved between uses. No Electron, no web view.

## Quick start

In PowerShell, on 64-bit Windows 11:

```powershell
irm https://raw.githubusercontent.com/KonyAHS/commandeasel/master/scripts/install.ps1 | iex
```

Then press **Alt+Space**.

This installs to `%LOCALAPPDATA%\Programs\CommandEasel` without admin rights, starts CommandEasel, and sets it to start with Windows. New versions install themselves.

> [!TIP]
> If another program already uses Alt+Space, such as PowerToys, press **Ctrl+Alt+Space** instead. CommandEasel takes over Alt+Space as soon as that program lets go of it.

<details>
<summary><b>Keyboard shortcuts</b></summary>

<br>

| Keys | Action |
| --- | --- |
| `Enter` | Do the main thing, shown on the green button |
| `Ctrl+Enter`, `Shift+Enter` | Do the second or third thing |
| `Tab` | Show everything you can do with the result |
| `↑` on the first result | Jump to the last one, which opens the same search in Everything |
| `Page Up`, `Page Down` | Move seven results at a time |
| `Esc` | Clear the text, then close |

</details>

<details>
<summary><b>Configuration</b></summary>

<br>

Type `commandeasel` in the palette and open **CommandEasel settings**. Changes apply the next time you open the palette.

| Setting | Default | Meaning |
| --- | --- | --- |
| `hotkey` | `alt+space` | Opens the palette |
| `fallback_hotkey` | `ctrl+alt+space` | Used while another program owns the hotkey |
| `ignore_in_fullscreen` | `true` | Stay closed while a game runs in exclusive fullscreen |
| `theme` | `auto` | `day`, `night`, or follow Windows |
| `auto_update` | `true` | Install new versions by itself |
| `search_url` | Google | Web search address, with `{}` for the text |
| `dictionary` | `true` | Look up Japanese words on jisho.org |
| `convert.currency` | `auto` | Home currency, such as `EUR` |
| `convert.time_zone` | `auto` | Home time zone, such as `tokyo` |

The [guide](docs/guide.md#settings) lists the rest.

</details>

<details>
<summary><b>Build from source</b></summary>

<br>

Requires [Rust](https://rustup.rs) with the MSVC build tools.

```powershell
git clone https://github.com/KonyAHS/commandeasel
cd commandeasel
powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Build
```

See [Development](docs/development.md) for the tests and the code layout.

</details>

<details>
<summary><b>Uninstall</b></summary>

<br>

```powershell
Stop-Process -Name commandeasel
Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run CommandEasel -ErrorAction Ignore
Remove-Item "$([Environment]::GetFolderPath('Programs'))\CommandEasel.lnk"
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\CommandEasel", "$env:LOCALAPPDATA\CommandEasel", "$env:APPDATA\CommandEasel"
```

The last line also deletes your settings and history.

</details>

## What to type

| Type | Get |
| --- | --- |
| `code`, `report.pdf`, `C:\Windows` | Apps, open windows, files and paths |
| `displays`, `bluetooth`, `blutooth` | The Windows settings page |
| `27500 yen`, `3*45 usd to sar, eur`, `2万円` | Currency conversion |
| `5'11`, `70kg`, `100f to c` | Heights, units and temperatures |
| `3pm est`, `time in tokyo` | Time zones |
| `150 + 15%`, `20% of 150` | Calculator |
| `可愛い`, `食べました` | What a Japanese word means |
| `5 min pasta`, `timers` | Start a timer, or see the running ones |
| `clipboard` | Clipboard history. Enter pastes |
| `ping 8.8.8.8`, `regedit` | Run a command |
| `github.com` | Open a website |
| `lock`, `restart`, `empty recycle bin` | System commands. The drastic ones ask first |

## Performance

Compared with Command Palette from Microsoft PowerToys, on the same PC:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/charts/memory-dark.svg">
  <img src="docs/charts/memory-light.svg" alt="Memory in use. After starting: CommandEasel 3.8 MB, Command Palette 151 MB. While searching: 7.9 and 159 MB. 20 seconds after closing: 0.6 and 159 MB." width="860">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/charts/size-dark.svg">
  <img src="docs/charts/size-light.svg" alt="Size. Download: CommandEasel 0.18 MB, Command Palette 72 MB. Installed: 0.39 and 179 MB." width="860">
</picture>

Searching takes about 0.25 ms per typed letter, and drawing the window about 1 ms. See [how this was measured](docs/performance.md).

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/currency.png" alt="Converting 27500 yen"><p align="center"><sub>Currency</sub></p></td>
    <td width="50%"><img src="docs/screenshots/clipboard.png" alt="Finding a copied picture by the text in it"><p align="center"><sub>Text inside copied pictures</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/files.png" alt="File search results"><p align="center"><sub>Files</sub></p></td>
    <td><img src="docs/screenshots/time-zones.png" alt="3pm Eastern time around the world"><p align="center"><sub>Time zones</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/wrong-keyboard.png" alt="Arabic letters finding a Windows settings page"><p align="center"><sub>Wrong keyboard language</sub></p></td>
    <td><img src="docs/screenshots/day.png" alt="The day theme"><p align="center"><sub>Day theme</sub></p></td>
  </tr>
</table>

## Privacy

Everything happens on your PC, and there is no telemetry. CommandEasel goes online for three things: exchange rates from [open.er-api.com](https://www.exchangerate-api.com/docs/free), new versions from GitHub, and Japanese words, which are looked up on [jisho.org](https://jisho.org) as you type them (`dictionary = false` turns that off). Nothing else you type is sent anywhere unless you choose to search the web.

## Learn more

- **[Guide](docs/guide.md)**: every kind of result, the settings file, updates, and what to do when something doesn't work.
- **[Performance](docs/performance.md)**: all the numbers, and how they were measured.
- **[Development](docs/development.md)**: adding your own results, the code layout, tests and releases.

## Contributing

CommandEasel is made for my own use, but [bug reports and suggestions](https://github.com/KonyAHS/commandeasel/issues) are welcome.
