# Development

- [Build and test](#build-and-test)
- [Adding a feature](#adding-a-feature)
- [Code layout](#code-layout)
- [Size](#size)
- [Releasing](#releasing)

## Build and test

You need [Rust](https://rustup.rs) with the MSVC build tools, on Windows 11.

```powershell
cargo test
cargo test first_alarm -- --ignored                                  # shows a real notification
cargo run --release --features tools -- --bench "bluetooth settings" # search and drawing times
```

To install your own build over the released one:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Build
```

The `tools` feature also adds `--shot`, which draws the palette into a picture without opening a window:

```powershell
cargo run --release --features tools -- --shot out.png --night 27500 yen
```

A plain `cargo build --release` works for trying things out. The release itself is made by `scripts/build.ps1`, see [Size](#size).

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

A new settings page is one line in `src/providers/settings.txt`.

## Code layout

- `src/core`: items, matching, ranking, history, config, engine. No drawing.
- `src/providers`: everything the palette can find.
- `src/platform`: thin wrappers around Windows (shell, clipboard, toasts, HTTP, Everything).
- `src/ui`: window, drawing, theme, tray icon.

## Size

What gets released comes from `scripts/build.ps1`, not from a plain `cargo build --release`. These things keep it
small, on the disk and in memory:

- Drawing happens on the CPU (`src/ui/gfx.rs`), with letters from DirectWrite. Direct2D is loaded only while a color
  emoji is on the screen.
- Downloads run in a second, short-lived copy of the program (`--get`), so the network parts of Windows never stay in
  memory. Threads end when they have been idle, and 15 seconds after closing the palette gives back what it can.
- There are no crates besides `windows` and `windows-numerics`. `src/core/data.rs` reads JSON and TOML, `src/platform/float.rs` uses the
  number formatting that Windows has.
- A panic ends the process right away, without a message. The palette then starts itself again
  (`survive_crashes` in `src/platform/mod.rs`), and what was typed is lost.

## Releasing

Set the version in `Cargo.toml`, commit, and push a matching tag such as `v0.2.0`. GitHub Actions tests, builds and publishes it, and installed copies pick it up within six hours.
