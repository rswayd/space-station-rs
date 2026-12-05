//! Chat on ss13-rs, as tg does it: the server validates `say`, picks hearers by range and builds
//! styled messages; the client only shows them (tgui-panel) and sends what the player typed.
//!
//! Features: `server` ([`server`]), `client` ([`client`]). Wire types are in `ss13_shared::chat`.

#[cfg(feature = "server")]
pub mod accents;
pub mod badges;
#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
mod common_words;
pub mod emoji;
#[cfg(feature = "server")]
pub mod emote;
pub mod emote_names;
#[cfg(feature = "server")]
pub mod language;
pub mod radio;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "server")]
pub mod speech;
#[cfg(feature = "server")]
pub mod speech_filter;
#[cfg(feature = "server")]
pub mod trauma_speech;

pub use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, MAX_MESSAGE_LEN, Span};

pub use ss13_shared::capitalize;
