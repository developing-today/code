//! The irc reference bridge core (#18845 slice 3, IDEA-0487 and
//! IDEA-0489): the first bridge of the outward app kinds in
//! `pkgs/id/book/research/research-apps.md`.
//!
//! - [`line`] parses IRC protocol lines and holds the channel and nick
//!   name rules with RFC 1459 case folding.
//! - [`bridge`] is the decision core: the app's declared source set and
//!   creation grant, the operator's identity mapping, importing channel
//!   messages as graph objects with travelling provenance and a visible
//!   quota, and the lines that post ID content back.
//!
//! The crate opens no connection and writes no store; a host does both.

pub mod bridge;
pub mod line;
