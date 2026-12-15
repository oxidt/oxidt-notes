//! The oxidt-notes Topcoat registry.
//!
//! Add it as a dependency next to `oxidt-notes-core`, then copy components into an app with
//! `topcoat ui add <name> --registry oxidt-notes`. See the README.
//!
//! Component sources compile as test modules so changes are checked before installation.

#[cfg(test)]
#[allow(dead_code)]
mod components;

#[cfg(test)]
mod lint;
