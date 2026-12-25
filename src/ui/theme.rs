//! Luna, retold. Glossy blue chrome with an orange hairline, a pale task pane, a
//! balloon-yellow answer card and one green button. Night keeps the chrome and
//! turns the page to deep navy rather than going grey.

use crate::core::config::{ThemeChoice, get};
use crate::core::item::Tone;
use crate::platform::registry;

/// Not premultiplied, 0 to 1.
#[derive(Clone, Copy)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(v: u32) -> Color {
    rgba(v, 1.0)
}
pub const fn rgba(v: u32, a: f32) -> Color {
    Color {
        r: ((v >> 16) & 255) as f32 / 255.0,
        g: ((v >> 8) & 255) as f32 / 255.0,
        b: (v & 255) as f32 / 255.0,
        a,
    }
}

pub type Stops = &'static [(f32, u32)];

pub struct Theme {
    pub night: bool,
    /// Header, top to bottom.
    pub header: Stops,
    pub footer: Stops,
    /// The lighter "notification area" at the end of the footer.
    pub tray: Stops,
    pub accent: u32,
    pub page: u32,
    pub text: u32,
    pub dim: u32,
    pub mark: u32,
    pub hover: u32,
    pub selection: Stops,
    pub selection_edge: u32,
    pub pane: Stops,
    pub pane_edge: u32,
    pub pane_text: u32,
    pub pane_title: u32,
    pub balloon: Stops,
    pub balloon_edge: u32,
    pub balloon_text: u32,
    pub balloon_dim: u32,
    pub input: u32,
    pub input_edge: u32,
    pub input_text: u32,
}

pub const GO: Stops = &[(0.0, 0x74C45C), (0.12, 0x4FAE3E), (0.5, 0x3A9A32), (1.0, 0x2C7F2A)];
pub const GO_HOVER: Stops = &[(0.0, 0x8AD673), (0.12, 0x62C04F), (0.5, 0x48AC3F), (1.0, 0x358F32)];
pub const GO_EDGE: u32 = 0x1F6420;

pub static DAY: Theme = Theme {
    night: false,
    header: &[(0.0, 0x2A83F7), (0.07, 0x4A9BFF), (0.14, 0x1C6AEE), (0.55, 0x0F55DC), (0.92, 0x1A66EE), (1.0, 0x0E48BE)],
    footer: &[(0.0, 0x5B9BF8), (0.08, 0x2F74EC), (0.5, 0x2361DB), (1.0, 0x1B4EBB)],
    tray: &[(0.0, 0x4FC3F7), (0.08, 0x1FA3EE), (0.5, 0x1690E2), (1.0, 0x0F78C8)],
    accent: 0xF08A24,
    page: 0xFFFFFF,
    text: 0x14213D,
    dim: 0x64728C,
    mark: 0x0B4FD0,
    hover: 0xE9F1FE,
    selection: &[(0.0, 0x4C8DF5), (1.0, 0x2A66D9)],
    selection_edge: 0x2057C4,
    pane: &[(0.0, 0xE1ECFD), (1.0, 0xC9DBFA)],
    pane_edge: 0x9CBEF2,
    pane_text: 0x16408F,
    pane_title: 0x0A2A6B,
    balloon: &[(0.0, 0xFFFEF0), (1.0, 0xFFF3C4)],
    balloon_edge: 0xE2C265,
    balloon_text: 0x2B2206,
    balloon_dim: 0x7A6726,
    input: 0xFFFFFF,
    input_edge: 0x0A3DA6,
    input_text: 0x14213D,
};

pub static NIGHT: Theme = Theme {
    night: true,
    header: &[(0.0, 0x2468D2), (0.07, 0x3C80E8), (0.14, 0x1A57C4), (0.55, 0x1046AC), (0.92, 0x1853C0), (1.0, 0x0B348A)],
    footer: &[(0.0, 0x3E78DA), (0.08, 0x2259BF), (0.5, 0x1A4AA8), (1.0, 0x133A8A)],
    tray: &[(0.0, 0x3AA2DC), (0.08, 0x1A82C6), (0.5, 0x1472B4), (1.0, 0x0D5C98)],
    accent: 0xF5922E,
    page: 0x0E1730,
    text: 0xEAF0FC,
    dim: 0x93A3C6,
    mark: 0x7FB2FF,
    hover: 0x18254A,
    selection: &[(0.0, 0x3C7BE8), (1.0, 0x2558C2)],
    selection_edge: 0x5B95F6,
    pane: &[(0.0, 0x16244A), (1.0, 0x111C3B)],
    pane_edge: 0x2A4078,
    pane_text: 0xBFD3FA,
    pane_title: 0xFFFFFF,
    balloon: &[(0.0, 0xFFF6CF), (1.0, 0xFBE7A3)],
    balloon_edge: 0xF5C95A,
    balloon_text: 0x2B2206,
    balloon_dim: 0x76621F,
    input: 0x0B1328,
    input_edge: 0x082869,
    input_text: 0xF2F6FF,
};

pub fn current() -> &'static Theme {
    match get().theme {
        ThemeChoice::Day => &DAY,
        ThemeChoice::Night => &NIGHT,
        ThemeChoice::Auto => {
            let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
            if registry::read_u32(key, "AppsUseLightTheme") == Some(0) { &NIGHT } else { &DAY }
        }
    }
}

/// Tile gradients behind white glyphs.
pub fn tile(t: Tone) -> Stops {
    match t {
        Tone::Blue => &[(0.0, 0x6DB1FF), (0.5, 0x3580F0), (1.0, 0x1F5FD0)],
        Tone::Green => &[(0.0, 0x86D46C), (0.5, 0x45A83B), (1.0, 0x2C852B)],
        Tone::Orange => &[(0.0, 0xFFC163), (0.5, 0xF3922B), (1.0, 0xD87412)],
        Tone::Red => &[(0.0, 0xFF9377), (0.5, 0xE5502F), (1.0, 0xC23517)],
        Tone::Violet => &[(0.0, 0xB9A2FA), (0.5, 0x8263DE), (1.0, 0x6345BE)],
        Tone::Teal => &[(0.0, 0x66D6D2), (0.5, 0x20A3A6), (1.0, 0x128086)],
        Tone::Slate => &[(0.0, 0xA5B4CC), (0.5, 0x7486A4), (1.0, 0x566783)],
    }
}
