//! The PDF engine of the command, from the same source file: the page and the
//! command must make the same bytes.
#[path = "../../tegas-cli/src/engine.rs"]
mod shared;

#[cfg(test)]
pub use shared::{hex, stamp};
pub use shared::{page_stamp, Engine};
