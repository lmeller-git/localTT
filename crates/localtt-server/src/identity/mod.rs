//! Credentials and the people they identify: the one home of bearer-token
//! handling.
//!
//! The rule this module enforces is that a raw token never leaves the site
//! that minted it and only its SHA-256 hash is stored on the roster.
//!
//! - [`ServerToken`]: minting and hashing (`hash_token` is crate-private).
//! - [`AuthIndex`], [`Viewer`], [`VerifiedSnapshot`]: the roster-derived lookup
//!   and the proof that a roster can be indexed.
//! - [`Registry`]: the shared, actor-maintained index handed to the HTTP
//!   middleware.
//! - `dm_key`: the DM key file lifecycle (reuse, adopt, rotate, legacy
//!   adoption).
//! - `invite`: player invite minting and invite-link construction.
//!
//! HTTP keeps only "extract the bearer, ask the registry, rate-limit".

mod dm_key;
mod index;
mod invite;
mod registry;
mod secret_file;
mod token;

pub use dm_key::{DmKeyError, DmKeyMode};
pub(crate) use dm_key::{DmSeat, resolve_dm_key};
pub(crate) use index::Credential;
pub use index::{AuthIndex, AuthIndexError, VerifiedSnapshot, Viewer};
pub(crate) use invite::{InviteSite, create_invite, reissue_invite, revoke_invite};
pub use registry::Registry;
pub use token::ServerToken;
pub(crate) use token::hash_token;
