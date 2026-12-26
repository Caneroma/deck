//! Host-owned macro registry, validation, and execution service.

pub mod actions;
mod ending;
pub mod few;
pub mod icon;
mod icon_files;
mod icon_html;
pub mod icons;
pub mod keys_to;
pub mod level;
#[cfg(test)]
mod music_limits_tests;
pub mod places;
pub mod probes;
pub mod program_keys;
mod program_mic;
pub mod registry;
pub mod script;
mod script_run;
pub mod service;
pub mod starter;
mod state;
mod store;
pub mod switch;
pub mod tiles;
#[cfg(test)]
mod timer_tests;
mod writer;

pub use actions::{MacroActions, SystemMacroActions};
pub use keys_to::KeysTo;
pub use program_mic::OfMic;
pub use registry::{MacroDefinition, MacroKind, MacroRegistry};
pub use script::{Interpreter, available_interpreters};
pub use service::{MacroService, MacroSettings};
pub use state::StateProbes;
pub use store::MacroStore;
pub use switch::{Switch, When};

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MacroError {
    #[error("invalid macros configuration: {0}")]
    InvalidConfig(String),
    #[error("macro not found: {0}")]
    NotFound(String),
    #[error("macro requires confirmation")]
    ConfirmRequired,
    #[error("macro is busy")]
    Busy,
    #[error("internal error: {0}")]
    Internal(String),
}
