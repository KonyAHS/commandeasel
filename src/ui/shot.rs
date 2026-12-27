//! Developer tools that run the real engine and renderer without a window:
//!   --shot out.png [--day|--night] [--scope id] [--select n] [--pane n] [--scale 2] [--wait ms] query...
//!   --bench query...
//!   --export-icon out.ico
//!   --answers queries.txt     what the converter makes of each line

use super::gfx::{Canvas, Kit, Painter, Rect};
use super::theme;
use super::view::{self, HEIGHT, Hit, State, WIDTH};
use crate::core::config;
use crate::core::engine::{Batch, Engine};
use crate::core::history::History;
use crate::core::item::Item;
use crate::providers;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Result};

struct Offscreen {
    painter: Painter,
    size: (usize, usize),
    scale: f32,
}

impl Offscreen {
    fn new(w: f32, h: f32, scale: f32) -> Self {
        Self { painter: Painter::default(), size: ((w * scale) as usize, (h * scale) as usize), scale }
    }

    fn draw<T>(&self, kit: &Kit, paint: impl FnOnce(&Canvas), done: impl FnOnce(&[u32]) -> T) -> T {
        self.painter.frame(kit, self.size, self.scale, paint, done)
    }

    fn save(&self, path: &str, pixels: &[u32]) -> Result<()> {
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &bytes)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(w, h)?;
            frame.WriteSource(&bitmap, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()
        }
    }
}

struct Session {
    engine: Engine,
    batches: mpsc::Receiver<Batch>,
}

impl Session {
    fn new() -> Self {
        config::reload();
        let (tx, batches) = mpsc::channel();
        let tx = Mutex::new(tx);
        let deliver = Arc::new(move |b| {
            let _ = tx.lock().unwrap().send(b);
        });
        let history = History::load(config::data_dir().join("shot-history.json"));
        let mut engine = Engine::new(providers::all(), history, deliver);
        engine.on_summon();
        std::thread::sleep(Duration::from_millis(1800));
        Self { engine, batches }
    }

    fn search(&mut self, q: &str, scope: Option<&str>) -> Vec<Item> {
        self.engine.search(q, scope);
        // When browsing, answers can still improve (pictures being read), and
        // there is no window here that would be told.
        for _ in 0..if scope.is_some() { 12 } else { 1 } {
            while let Ok(b) = self.batches.recv_timeout(Duration::from_millis(400)) {
                self.engine.accept(b);
            }
            self.engine.ask_again(q, scope);
        }
        self.engine.current(q, scope)
    }
}

pub fn run(tool: &str, args: &[String]) -> Result<()> {
    let kit = Kit::default();
    match tool {
        "--export-icon" => export_icon(&kit, &args[0]),
        "--answers" => {
            config::reload();
            providers::convert::currency::refresh_if_stale();
            std::thread::sleep(Duration::from_millis(2500));
            for q in std::fs::read_to_string(&args[0]).unwrap_or_default().lines() {
                match providers::convert::convert(q, &config::get()) {
                    Some(r) => println!("{q}\t{}\t{}\t{}", r.answers[0].out, r.answers[0].copy, r.answers.len()),
                    None => println!("{q}\t-"),
                }
            }
            Ok(())
        }
        "--bench" => bench(&kit, &args.join(" ")),
        _ => shot(&kit, args),
    }
}

fn shot(kit: &Kit, args: &[String]) -> Result<()> {
    let mut theme = theme::current();
    let (mut scope, mut select, mut pane, mut scale, mut wait) = (None, 0, None, 1.5f32, 0);
    let mut words = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--day" => theme = &theme::DAY,
            "--night" => theme = &theme::NIGHT,
            "--scope" => scope = it.next().cloned(),
            "--select" => select = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--pane" => pane = it.next().and_then(|v| v.parse().ok()),
            "--scale" => scale = it.next().and_then(|v| v.parse().ok()).unwrap_or(1.0),
            // For answers from the internet.
            "--wait" => wait = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            _ => words.push(a.as_str()),
        }
    }
    let query = words.join(" ");
    let mut session = Session::new();
    let mut items = session.search(&query, scope.as_deref());
    if wait > 0 {
        std::thread::sleep(Duration::from_millis(wait));
        items = session.engine.current(&query, scope.as_deref());
    }
    let name = scope.as_deref().and_then(|s| session.engine.scope(s));
    let out = Offscreen::new(WIDTH, HEIGHT, scale);
    let state = State {
        theme,
        query: &query,
        ghost_text: Some(&query),
        placeholder: name.map_or(super::app::PLACEHOLDER, |s| s.placeholder),
        scope: name.map(|s| s.title),
        items: &items,
        selected: select,
        scroll: view::reveal(&items, select, 0.0),
        highlight: None,
        pane,
        hover: Hit::Nothing,
        confirming: false,
        flash: None,
        status: &super::app::status(&session.engine),
    };
    // First pass requests the icons, second one has them.
    out.draw(kit, |c| view::draw(c, &state), |_| ());
    kit.wait_for_icons();
    out.draw(kit, |c| view::draw(c, &state), |p| out.save(&args[0], p))?;
    for i in items.iter().take(12) {
        println!("{:5}  {:10} {}  |  {}", i.score, i.kind, i.title, i.subtitle);
    }
    Ok(())
}

fn bench(kit: &Kit, query: &str) -> Result<()> {
    let mut s = Session::new();
    let out = Offscreen::new(WIDTH, HEIGHT, 1.0);
    let chars: Vec<char> = query.chars().collect();
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    const ROUNDS: u32 = 200;
    for _ in 0..ROUNDS {
        for n in 1..=chars.len() {
            let q: String = chars[..n].iter().collect();
            let t = Instant::now();
            let items = s.engine.search(&q, None);
            let e = t.elapsed();
            std::hint::black_box(items);
            worst = worst.max(e);
            total += e;
        }
    }
    println!(
        "search: {} µs average per keystroke, {} worst",
        (total / (ROUNDS * chars.len() as u32)).as_micros(),
        worst.as_micros()
    );
    let items = s.search(query, None);
    let state = State {
        theme: theme::current(),
        query,
        ghost_text: Some(query),
        placeholder: "",
        scope: None,
        items: &items,
        selected: 0,
        scroll: 0.0,
        highlight: None,
        pane: None,
        hover: Hit::Nothing,
        confirming: false,
        flash: None,
        status: "",
    };
    out.draw(kit, |c| view::draw(c, &state), |_| ());
    kit.wait_for_icons();
    out.draw(kit, |c| view::draw(c, &state), |_| ());
    let t = Instant::now();
    for _ in 0..ROUNDS {
        out.draw(kit, |c| view::draw(c, &state), |_| ());
    }
    println!("draw:   {} µs average per frame", (t.elapsed() / ROUNDS).as_micros());
    Ok(())
}

fn export_icon(kit: &Kit, path: &str) -> Result<()> {
    let dir = std::env::temp_dir();
    let mut images = Vec::new();
    for size in [16u32, 20, 24, 32, 48, 64, 256] {
        let out = Offscreen::new(size as f32, size as f32, 1.0);
        let tmp = dir.join(format!("commandeasel-{size}.png")).to_string_lossy().into_owned();
        let logo = |c: &Canvas| c.logo(Rect::new(0.0, 0.0, size as f32, size as f32));
        out.draw(kit, logo, |p| out.save(&tmp, p))?;
        images.push((size, std::fs::read(&tmp).unwrap_or_default()));
        let _ = std::fs::remove_file(tmp);
    }
    let mut ico = vec![0, 0, 1, 0, images.len() as u8, 0];
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in &images {
        let s = if *size == 256 { 0 } else { *size as u8 };
        ico.extend([s, s, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    images.iter().for_each(|(_, png)| ico.extend(png));
    std::fs::write(path, ico).map_err(|e| windows::core::Error::from_hresult(windows::core::HRESULT(e.raw_os_error().unwrap_or(-1))))
}
