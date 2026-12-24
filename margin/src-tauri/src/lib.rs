//! The app's protocol types live in `ht2_client`, shared with every client.
pub use ht2_client::model;
// The app refers to this library by name, as it did when it was a separate binary.
extern crate self as margin_core;

#[cfg(feature = "desktop")]
pub mod app;

pub mod app_actions;
pub mod apply;
pub mod attachments;
pub mod cli;
pub mod config;
pub mod config_repo;
pub mod daemon;
pub mod desk;
pub mod devices;
pub mod files;
pub mod git;
pub mod group;
pub mod harness;
pub mod paths;
pub mod prompts;
pub mod service;
pub mod sidebar;
pub mod store;
pub mod terminal;
pub mod thread_info;
pub mod worktrees;
