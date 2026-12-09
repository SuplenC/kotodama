//! The Folder source Bundled extension, as a library: finding projects and scripts in the folders
//! the config names, watching them, and the Items they become; and reading a git reference in the
//! Selected text, with the forges the projects' remotes are on.
//!
//! # Owns
//!
//! - The config table: `settings`.
//! - Finding projects (`projects`) and scripts (`scripts`), and searching again when the folders
//!   change (`scan`).
//! - The forges, and the repository a remote names: `forge`.
//! - Reading a git reference in the Selected text: `reference`.
//! - Ranking the projects on a forge for the View a bare `#123` pushes, off the protocol loop:
//!   `recency`.
//! - The Items they become, the Reading of a git reference, and their Action ids: `items`.
//!
//! # Not here
//!
//! - The protocol loop, and starting what an Action runs: `main.rs`.
//! - The file watcher and the launcher: `kotodama_extension::watch` and
//!   `kotodama_extension::launch`.

#![forbid(unsafe_code)]

pub mod forge;
pub mod items;
pub mod projects;
pub mod recency;
pub mod reference;
pub mod scan;
pub mod scripts;
pub mod settings;
