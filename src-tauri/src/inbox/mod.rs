mod associate;
pub mod imap;
pub mod mime;
mod sync;
mod views;

pub use associate::{DecisionInput, classify, review};
pub(crate) use associate::{conversation, link_outgoing};
pub use sync::*;
pub use views::*;
