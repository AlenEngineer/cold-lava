//! The lode engine: a workspace of Markdown notes read as data.
//!
//! Every client (the CLI, the app, any script) goes through these functions and the types in
//! `model`. Nothing else writes to a workspace.

pub mod agenda;
pub mod backfill;
mod blocks;
pub mod edit;
pub mod fields;
mod fold;
pub mod history;
pub mod import;
pub mod mine;
pub mod model;
pub mod parse;
pub mod places;
pub mod query;
pub mod recur;
pub mod render;
pub mod resolve;
pub mod settings;
pub mod watch;
pub mod when;
pub mod workspace;
pub mod write;

pub use model::*;
pub use workspace::Workspace;
