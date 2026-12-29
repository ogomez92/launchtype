//! Pure, GUI-free core of Launchtype: data models, fuzzy search, persistence,
//! settings, and the traits (`Speaker`, `Clock`) that services/app implement.
//! Everything here is deterministic and unit-tested; no native dependencies.

pub mod ai_auth;
pub mod alarms;
pub mod apps;
pub mod bitwarden;
pub mod bitwarden_export;
pub mod calendar;
pub mod check;
pub mod chrome;
pub mod clipboard_history;
pub mod imaging;
pub mod clock;
pub mod emoji;
pub mod i18n;
pub mod merge;
pub mod mode;
pub mod model;
pub mod paths;
pub mod placeholders;
pub mod portable;
pub mod query;
pub mod realtime;
pub mod search;
pub mod settings;
pub mod snippet_vars;
pub mod sort;
pub mod speech;
pub mod stats;
pub mod steam;
pub mod storage;
pub mod tasks;
pub mod timers;
pub mod totp;
pub mod uninstall;
pub mod units;
pub mod vault;
pub mod vault_blob;
pub mod vault_dates;
