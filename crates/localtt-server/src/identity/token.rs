//! Bearer-token minting and hashing.

use std::{
    fmt::{self, Write as _},
    sync::Arc,
};

use localtt_core::types::TokenHash;
use sha2::{Digest, Sha256};

/// A bearer token, usually the DM key persisted on disk.
///
/// `Debug` is redacted; use [`Self::expose`] only where the token is
/// intentionally shown or written.
#[derive(Clone)]
pub struct ServerToken {
    secret: Arc<str>,
}

impl ServerToken {
    /// Generates a 256-bit token from the OS entropy source.
    ///
    /// # Panics
    ///
    /// Panics when the OS entropy source is unavailable; there is no meaningful
    /// fallback secret.
    #[must_use]
    #[inline]
    pub fn generate() -> Self {
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes).expect("the OS entropy source is available");
        let mut secret = String::with_capacity(64);
        for byte in bytes {
            write!(&mut secret, "{byte:02x}").expect("writing to a String cannot fail");
        }
        Self {
            secret: Arc::from(secret),
        }
    }

    /// Wraps an externally supplied secret.
    ///
    /// Tests, key-file loading and embedders use this; production callers mint a
    /// new key with [`Self::generate`] so the token has 256 bits of entropy.
    #[must_use]
    #[inline]
    pub fn from_secret(secret: impl Into<String>) -> Self {
        Self {
            secret: Arc::from(secret.into()),
        }
    }

    /// The token value, for the one-time startup print and token file.
    #[must_use]
    #[inline]
    pub fn expose(&self) -> &str {
        &self.secret
    }

    /// The SHA-256 digest persisted on the roster.
    #[must_use]
    #[inline]
    pub fn hash(&self) -> TokenHash {
        hash_token(self.expose())
    }
}

impl fmt::Debug for ServerToken {
    #[inline]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ServerToken(<redacted>)")
    }
}

/// SHA-256 of a raw token as a lowercase-hex digest.
#[must_use]
#[inline]
pub(crate) fn hash_token(token: &str) -> TokenHash {
    let digest = Sha256::digest(token.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        write!(&mut hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    TokenHash::parse(&hex).expect("a SHA-256 digest is 64 lowercase hex characters")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generated_token_is_256_bits_of_hex() {
        let token = ServerToken::generate();
        assert_eq!(token.expose().len(), 64);
        assert!(token.expose().bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(format!("{token:?}"), "ServerToken(<redacted>)");
    }

    #[test]
    fn hash_token_matches_a_known_sha256_vector() {
        assert_eq!(
            hash_token("abc").as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_token_hashes_to_its_own_digest() {
        let token = ServerToken::from_secret("abc");
        assert_eq!(token.hash(), hash_token("abc"));
    }
}
