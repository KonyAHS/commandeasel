<img src="assets/icon.svg" width="64" height="64" alt="">

# CommandEasel

A fast, native command palette for Windows. Press **Alt+Space** and type; there are no prefixes to learn.

| Type | Get |
| --- | --- |
| `displays`, `bluetooth`, `blutooth` | The Windows settings page |
| `27500 yen`, `3*45 usd to sar, eur`, `2万円` | Currency conversion |
| `5'11`, `70kg`, `3pm est`, `time in tokyo` | Lengths, units, time zones |
| `150 + 15%` | Calculator |
| `5 min pasta`, `timers` | Timers that ring even if CommandEasel is closed |
| `code`, `report.pdf`, `C:\Windows` | Apps, open windows, files (needs [Everything](https://voidtools.com) running), paths |
| `clipboard` | Clipboard history with picture previews; also finds text inside pictures. Enter pastes |
| `ping 8.8.8.8` | Runs a command |
| `lock`, `restart` | System commands; the drastic ones ask first |
| `يهسؤخقي` | Discord: typing with the wrong keyboard language still works, for any layout Windows has installed |

**Enter** does the main thing, **Ctrl+Enter** and **Shift+Enter** the second and third, **Tab** shows them all.

**Up** from the first result jumps to the last one, which opens the same search in Everything.
Among files, programs (`.exe`) come first.

## Install

In PowerShell, on 64-bit Windows 11:

    irm https://raw.githubusercontent.com/KonyAHS/commandeasel/master/scripts/install.ps1 | iex

This installs to `%LOCALAPPDATA%\Programs\CommandEasel`, starts it, and sets it to start with Windows.
If another program holds Alt+Space (PowerToys, for example), Ctrl+Alt+Space works until that program lets go.

Type `commandeasel` in the palette for its settings, updates, starting with Windows, and quitting.
Settings are in `%APPDATA%\CommandEasel\config.toml` and apply the next time the palette opens.
Currency and time zone follow Windows unless you set them there.

Text in copied pictures is read on your PC by the recogniser built into Windows, in every language that has its
optional OCR feature installed. It starts when you open the clipboard history, and nothing it finds is saved.

New versions install themselves from the GitHub releases. Set `auto_update = false` to turn that off.

## Adding a feature

Every kind of result comes from one `Provider`. Write a file in `src/providers/` and add it to `all()` in
`src/providers/mod.rs`. Ranking, history, threading and drawing need no changes.

```rust
pub struct Dice;

impl Provider for Dice {
    fn id(&self) -> &'static str {
        "dice"
    }
    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.lower == "dice" {
            let roll = (now() % 6 + 1).to_string();
            out.push(
                Item::new("dice:roll", &roll, "Dice", Icon::Glyph('\u{e7fc}', Tone::Violet))
                    .score(rank::CERTAIN)
                    .task(Task::inline("Copy", "copy", '\u{e8c8}', move || {
                        clipboard::copy(&roll);
                        Outcome::Hide
                    })),
            );
        }
    }
}
```

Optional methods: `speed` (return `Background` if a query can block), `scope` (makes it browsable),
`on_summon` (refresh data), `status` (footer text), `last_row` (a row below all results) and `resolve` (lets items
appear on the home list).

A new settings page is one line in `src/providers/settings_table.rs`.

## Layout

- `src/core`: items, matching, ranking, history, config, engine. No drawing.
- `src/providers`: everything the palette can find.
- `src/platform`: thin wrappers around Windows (shell, clipboard, toasts, HTTP, Everything).
- `src/ui`: window, Direct2D drawing, theme, tray icon.

## Checks

    cargo test
    cargo test first_alarm -- --ignored            # shows a real notification
    cargo run --release -- --bench "bluetooth settings"

To install a build of your own checkout: `powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Build`

## Releasing

Set the version in `Cargo.toml`, commit, and push a matching tag such as `v0.2.0`. GitHub Actions tests, builds and
publishes it, and installed copies pick it up within six hours.
