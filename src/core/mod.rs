//! Platform-neutral heart of the palette: what an item is, how it is matched,
//! ranked and remembered. Nothing in here draws or talks to Windows.

pub mod config;
pub mod data;
pub mod engine;
pub mod history;
pub mod item;
pub mod map;
pub mod matcher;
pub mod provider;
