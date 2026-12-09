//! A workspace in memory: every note parsed, links resolved, backlinks known.

use crate::model::{Event, Link, Note, RelPath, Settings};
use crate::watch::News;
use std::io;
use std::path::Path;

pub struct Workspace {}

impl Workspace {
    /// Scans `root`: every `.md` file is a note, every other file can be linked to. Hidden
    /// folders, `node_modules` and symlinks are skipped.
    pub fn open(_root: &Path) -> io::Result<Self> {
        todo!("Workspace::open")
    }

    pub fn root(&self) -> &Path {
        todo!()
    }

    pub fn settings(&self) -> &Settings {
        todo!()
    }

    /// Sorted by path.
    pub fn notes(&self) -> Box<dyn Iterator<Item = &Note> + '_> {
        todo!()
    }

    pub fn note(&self, _path: &RelPath) -> Option<&Note> {
        todo!()
    }

    /// Every link in another note (or this one) that resolves to `path`, with the note it is in.
    pub fn backlinks(&self, _path: &RelPath) -> Vec<(RelPath, Link)> {
        todo!()
    }

    /// Reads one file again from disk (added, changed or gone) and says what happened, or
    /// `None` when nothing changed for a client.
    pub fn reload(&mut self, _path: &RelPath) -> Option<Event> {
        todo!()
    }

    /// Reads settings and every file again.
    pub fn rescan(&mut self) -> io::Result<()> {
        todo!()
    }

    /// Applies what the watcher heard.
    pub fn heard(&mut self, _news: News) -> Vec<Event> {
        todo!()
    }
}
