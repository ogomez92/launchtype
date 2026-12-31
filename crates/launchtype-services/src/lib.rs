//! Effectful services: clipboard access + polling, sounds, process launching,
//! snippet/steam loading, timer/alarm scheduling and persistence. Pure logic
//! lives in `launchtype-core`; this crate does the I/O.

pub mod ai;
pub mod alerts;
pub mod apps;
pub mod apps_cache;
pub mod audio_devices;
pub mod check;
pub mod chrome;
pub mod clipboard;
pub mod google_calendar;
pub mod media;
pub mod notebrook;
pub mod placeholders;
pub mod poller;
pub mod portable;
pub mod program;
pub mod realtime;
pub mod runner;
pub mod scheduler;
pub mod screenshot;
pub mod snippets;
pub mod sounds;
pub mod ssh;
pub mod steam;
pub mod stores;
pub mod tasks;
pub mod transcribe;
pub mod uninstall;
pub mod vault;

/// Shared User-Agent for every outbound HTTP request (same string as the
/// Python realtime service).
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) launchtype";
