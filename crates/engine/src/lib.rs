//! The lode engine: a workspace of Markdown notes read as data.
//!
//! Every client (the CLI, the app, any script) goes through these functions and the types in
//! `model`. Nothing else writes to a workspace: `write`, like every module no client calls, is
//! private to the engine.

pub mod agenda;
pub mod backfill;
mod blocks;
pub mod edit;
pub mod fields;
mod fold;
mod follow;
mod frontmatter;
pub mod history;
pub mod import;
pub mod mine;
pub mod model;
mod parse;
pub mod places;
pub mod query;
pub mod recur;
pub mod render;
mod resolve;
pub mod settings;
pub mod watch;
pub mod when;
mod workspace;
mod write;

pub use model::*;
pub use parse::marks;
pub use workspace::Workspace;
