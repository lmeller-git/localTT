//! The shared, actor-maintained credential registry.

use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use localtt_core::types::{Campaign, PlayerId, TokenHash};

use super::index::AuthIndex;

/// The current [`AuthIndex`] plus whether the last refresh failed.
///
/// The actor refreshes it after every committed change to the roster; the HTTP
/// middleware reads it through [`crate::app::AppHandle::auth_index`] without an
/// actor round-trip.
#[derive(Debug)]
pub struct Registry {
    state: RwLock<State>,
}

#[derive(Debug)]
struct State {
    index: Arc<AuthIndex>,
    degraded: bool,
}

impl Registry {
    /// Starts from the index of a verified snapshot.
    pub(crate) fn new(index: AuthIndex) -> Self {
        Self {
            state: RwLock::new(State {
                index: Arc::new(index),
                degraded: false,
            }),
        }
    }

    /// The current index.
    #[must_use]
    #[inline]
    pub fn index(&self) -> Arc<AuthIndex> {
        Arc::clone(&self.read().index)
    }

    /// Rebuilds the index from the just-committed roster.
    ///
    /// A build failure means a command wrote a roster the engine's own checks
    /// should have refused. The previous index is kept (the new token cannot
    /// authenticate), the failure is logged loudly, and the registry is marked
    /// degraded until a later refresh succeeds: [`Self::admits`] then refuses
    /// every token, so an unindexable roster cannot keep a stale credential
    /// alive.
    pub(crate) fn refresh(&self, campaign: &Campaign) {
        match AuthIndex::build(campaign) {
            Ok(index) => {
                let mut state = self.write();
                state.index = Arc::new(index);
                state.degraded = false;
            }
            Err(error) => {
                self.write().degraded = true;
                tracing::error!(%error, "the committed roster cannot be indexed; keeping the previous auth index");
            }
        }
    }

    /// Whether the last refresh failed.
    pub(crate) fn is_degraded(&self) -> bool {
        self.read().degraded
    }

    /// Whether `hash` still resolves to `viewer` on a healthy registry.
    pub(crate) fn admits(&self, hash: &TokenHash, viewer: PlayerId) -> bool {
        let state = self.read();
        !state.degraded
            && state
                .index
                .lookup(hash)
                .is_some_and(|authenticated| authenticated.id == viewer)
    }

    fn read(&self) -> RwLockReadGuard<'_, State> {
        self.state
            .read()
            .expect("the auth registry lock is not poisoned")
    }

    fn write(&self) -> RwLockWriteGuard<'_, State> {
        self.state
            .write()
            .expect("the auth registry lock is not poisoned")
    }
}
