pub mod dates;
pub mod drag_out;
pub mod fingerprint;
pub mod i18n;
pub mod lecture;
pub mod model;
pub mod office;
pub mod orientation;
pub mod ocr_reread;
pub mod pages;
pub mod paperwork_import;
pub mod paperwork_worker;
pub mod pdf;
pub mod query;
pub mod reference;
pub mod platform;
#[cfg(windows)]
pub mod scanner;
#[cfg(not(windows))]
#[path = "scanner_other.rs"]
pub mod scanner;
pub mod storage;
pub mod suggest;
pub mod store;
pub mod thumbs;
pub mod update;
pub mod watch_import;
pub mod words;
