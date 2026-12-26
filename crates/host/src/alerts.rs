//! The alerts the PC keeps for all devices: what an AI chat asks or has ended with, and
//! what a button's run failed with. `book` holds the list and its rules; each source
//! turns what it sees into changes of the list. A device gets what its rights allow.

pub mod book;
pub mod button_source;
pub mod chat_source;
pub mod service;

use book::Change;

/// A place alerts come from. It looks at what it reads, handed in as `Input`, and says
/// what changed since its last look. The list takes the changes in; a new source adds
/// only its own reads.
pub trait Source {
    /// What the source reads.
    type Input: ?Sized;
    /// Looks at the input now, at `now_ms` on the wall clock, and returns what changed.
    fn look(&mut self, input: &Self::Input, now_ms: u64) -> Vec<Change>;
}

#[cfg(test)]
mod privacy_tests;
