# CommandEasel guide

- [Opening and closing](#opening-and-closing)
- [Using a result](#using-a-result)
- [Apps, windows and settings](#apps-windows-and-settings)
- [Files](#files)
- [Commands, paths and websites](#commands-paths-and-websites)
- [Currency](#currency)
- [Calculator, lengths and units](#calculator-lengths-and-units)
- [Time zones](#time-zones)
- [Japanese dictionary](#japanese-dictionary)
- [Timers](#timers)
- [Clipboard history](#clipboard-history)
- [System commands](#system-commands)
- [Wrong keyboard language](#wrong-keyboard-language)
- [Settings](#settings)
- [Updates](#updates)
- [Where things are stored](#where-things-are-stored)
- [Troubleshooting](#troubleshooting)

## Opening and closing

Press **Alt+Space**. The palette opens on the screen your mouse is on. Press it again, or press `Esc`, to close it.

If another program already uses Alt+Space, such as PowerToys, **Ctrl+Alt+Space** works until that program lets go. Both keys can be changed in the [settings](#settings).

While a game runs in exclusive fullscreen, the palette stays closed.

The tray icon also opens the palette. Right-click it for the settings, starting with Windows, and quitting.

## Using a result

| Keys | Action |
| --- | --- |
| `↑`, `↓` | Move. Going past either end wraps around |
| `Page Up`, `Page Down` | Move seven results at a time |
| `Enter` | The main action, named on the green button |
| `Ctrl+Enter`, `Shift+Enter` | The second and third action |
| `Tab`, or `→` at the end of the text | Show every action, then pick one with the arrows and `Enter` |
| `Backspace` in an empty box | Leave a list such as the clipboard history |
| `Esc` | One step back: the actions, the text, the list, then close |

Before you type anything, the palette lists what you use most. What you pick also moves up in later searches.

## Apps, windows and settings

- **Apps**: everything in the Start menu, including Store apps. The name of the program file works too, so `winword` finds Word. You can also run an app as admin, show it in its folder, or copy its path.
- **Open windows**: windows that match show up in a normal search. Type `windows` and open **Open windows** to see them all. `Ctrl+Enter` closes a window.
- **Settings**: 154 pages of the Settings app and classic tools such as Device Manager and Environment variables. Everyday words work: `monitor`, `dark mode`, `refresh rate`, `uninstall`.

Small typos are fine everywhere: `blutooth` finds Bluetooth.

## Files

File search needs [Everything](https://www.voidtools.com) installed and running. Without it, everything else still works.

- Programs (`.exe`) come first, then files you changed recently and files in your own folders.
- The last row opens the same search in Everything. Press `↑` on the first result to jump there.
- Everything's own syntax works, such as `ext:pdf invoice`.
- Type `files` and open **Files** to search files only.
- Folders can be opened in Terminal from the action list.

To hide folders from the results, add part of their path to `files.exclude`.

## Commands, paths and websites

- **Commands**: any program on your `PATH`, with its arguments. `ping 8.8.8.8` runs in a terminal that stays open so you can read the output. `Ctrl+Enter` runs it as admin.
- **Paths**: `C:\Windows`, `~\Documents`, `%APPDATA%` and `\\server\share`.
- **Websites**: `github.com`, `localhost:3000` and `192.168.1.1` open in your browser.
- **Web search**: always among the last results. Change `search_url` to use something other than Google.

## Currency

Type an amount and a currency in any order: `27500 yen`, `¥27500`, `usd 100`, `5k yen`, `2万円`, `100 ريال`. You get your home currency first, then the ones in `other_currencies`.

- Name one or more targets to get just those: `3*45 usd to sar, eur`.
- `Enter` copies the number, and `Ctrl+Enter` copies it with the currency.
- Your home currency follows the Windows region unless you set `convert.currency`.
- Rates come from [open.er-api.com](https://www.exchangerate-api.com/docs/free). They are fetched again when they are older than six hours, and the last ones keep working offline. Each result shows the date of its rates.

## Calculator, lengths and units

- **Calculator**: `150 + 15%`, `20% of 150`, `(3+4)*1,500`, `sqrt(2)^2`, `2pi`. Functions: `sqrt`, `cbrt`, `abs`, `ln`, `log`, `log2`, `exp`, `sin`, `cos`, `tan`, `round`, `floor`, `ceil`. Angles are in radians.
- **Heights and lengths**: `5'11`, `5 ft 11 in`, `180cm`, `10 in to cm`.
- **Units**: length, mass, temperature, volume, area, speed, time, data, energy, pressure and power. `70kg` alone gives the usual counterpart, and `5 miles to km` gives exactly what you ask for.

## Time zones

- `3pm est` shows that time in your own zone, then in every zone of your `world_clock`.
- `time in tokyo` shows the time there now.
- Dates work too: `tomorrow 9am pst to riyadh`, `5 jan 2027 9am pst`.

Cities, countries, abbreviations and offsets such as `utc+9` are all understood, and daylight saving time is taken into account.

## Japanese dictionary

Type a Japanese word, such as `可愛い`, `食べました` or just `あどけ`, and pause for a moment. The card shows its reading and what it means in English, and words that sound the same are listed below it.

- `Enter` opens the word on [jisho.org](https://jisho.org), `Ctrl+Enter` copies the meaning and `Shift+Enter` copies the word.
- Looking a word up needs an internet connection and usually takes about a second. Only text of up to 20 characters that is entirely Japanese is sent to jisho.org. Set `dictionary = false` to turn it off.
- The entries come from [JMdict](https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project), the free dictionary behind Jisho.

## Timers

Type a duration, with a label if you like: `5 min`, `1h 30m`, `90s`, `10 min pasta`, `timer 10`. The longest is seven days.

Timers are handed to Windows as scheduled notifications, so they ring even if CommandEasel is closed. The next one counts down in the corner of the palette. Type `timers` to see or cancel them.

## Clipboard history

Type `clipboard` and press `Enter` to browse it. `Enter` pastes into the window you came from, and `Ctrl+Enter` only copies.

This is the same history as `Win+V`, so it has to be turned on in Windows. If it's off, the palette shows a link to the setting.

- Pictures show a preview, and you can search for the text inside them. It is read on your PC by the recogniser built into Windows, in every language that has its optional OCR feature installed.
- Reading starts when you open the clipboard history, and nothing it finds is saved.
- What you copied only shows up here, never in a normal search.

## System commands

`lock`, `sleep`, `hibernate`, `sign out`, `shut down`, `restart`, `restart to uefi firmware`, `turn off display`, `empty recycle bin` and `restart explorer`.

Anything that closes programs or deletes something asks for a second `Enter` first.

## Wrong keyboard language

If you type with the wrong keyboard language on, CommandEasel also searches for what those keys mean on your Latin layout. For example, `يهسؤخقي` is `discord` typed on an Arabic keyboard. This works for every layout installed in Windows.

## Settings

Type `commandeasel` and open **CommandEasel settings** to edit `config.toml`. Changes apply the next time you open the palette. If there is a mistake in the file, the palette tells you what it is and keeps using the last settings that worked.

| Setting | Default | Meaning |
| --- | --- | --- |
| `hotkey` | `"alt+space"` | Opens the palette. Combine `alt`, `ctrl`, `shift` and `win` with a letter, a digit, `space`, `tab`, `enter`, `` ` `` or `f1` to `f24` |
| `fallback_hotkey` | `"ctrl+alt+space"` | Used while another program owns `hotkey` |
| `ignore_in_fullscreen` | `true` | Stay closed while a game runs in exclusive fullscreen |
| `theme` | `"auto"` | `"day"`, `"night"`, or `"auto"` to follow Windows |
| `animations` | `true` | Smooth movement of the selection |
| `auto_update` | `true` | Install new versions by itself |
| `search_url` | Google | Web search address. `{}` is replaced by what you typed |
| `dictionary` | `true` | Look up Japanese words on jisho.org |

Under `[convert]`:

| Setting | Default | Meaning |
| --- | --- | --- |
| `currency` | `"auto"` | Home currency, such as `"EUR"`. `"auto"` follows the Windows region |
| `other_currencies` | `["USD", "EUR", "GBP"]` | Shown after the home currency |
| `time_zone` | `"auto"` | Home time zone as a city, such as `"tokyo"`. `"auto"` follows Windows |
| `world_clock` | ten cities | The zones listed for a time such as `3pm est` |

Under `[files]`:

| Setting | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Search files through Everything |
| `exclude` | `node_modules`, `.git` and other clutter | Files with any of these in their path are left out |

## Updates

CommandEasel looks for a new version shortly after it starts and every six hours. The download is checked against the SHA-256 checksum GitHub publishes, and the new version starts once the palette is closed.

Type `update commandeasel` to check now, or to see your version. Set `auto_update = false` to turn automatic updates off. You can then update by running the [install command](../README.md#quick-start) again.

## Where things are stored

| Place | Content |
| --- | --- |
| `%LOCALAPPDATA%\Programs\CommandEasel` | The program |
| `%APPDATA%\CommandEasel\config.toml` | Your settings |
| `%LOCALAPPDATA%\CommandEasel` | Exchange rates, and what you picked before |

Starting with Windows is a `CommandEasel` entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Turning it off removes the entry.

## Troubleshooting

- **The palette vanished while you were typing**: if CommandEasel crashes, it starts itself again right away, and only what you had typed is lost. If it crashes just after starting, it stays closed. Please [report it](https://github.com/KonyAHS/commandeasel/issues).
- **Alt+Space opens something else**: another program owns it. Use Ctrl+Alt+Space, or change the shortcut in that program.
- **No files in the results**: check that Everything is running, and that `files.enabled` is `true`.
- **A file is missing**: its folder may be in `files.exclude`. The last row shows the search in Everything without that filter.
- **No currency results**: the first use needs an internet connection to fetch the rates.
- **Text in pictures isn't found**: install the optional OCR feature for that language in Windows, under **Settings → Time & language → Language & region**.
- **Windows warns about the exe**: this can happen if you download it from the release page yourself, because it isn't signed.
