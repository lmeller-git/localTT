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

#[cfg(test)]
mod tests {
    use localtt_core::builders::CampaignBuilder;

    use super::*;
    use crate::identity::hash_token;

    fn campaign_with(tokens: &[(&str, &str)]) -> (Campaign, Vec<PlayerId>) {
        let mut builder = CampaignBuilder::new("Registry");
        let ids: Vec<PlayerId> = tokens
            .iter()
            .enumerate()
            .map(|(index, (name, _))| {
                if index == 0 {
                    builder.dm(*name)
                } else {
                    builder.player(*name)
                }
            })
            .collect();
        let mut campaign = builder.build();
        for (seat, (_, token)) in campaign.players.iter_mut().zip(tokens) {
            seat.token_hash = Some(hash_token(token));
        }
        (campaign, ids)
    }

    #[test]
    fn a_successful_refresh_swaps_the_index_and_clears_degraded() {
        // Arrange
        let (old, _) = campaign_with(&[("DM", "old")]);
        let registry = Registry::new(AuthIndex::build(&old).expect("indexable"));
        let (duplicate, _) = campaign_with(&[("DM", "same"), ("Alex", "same")]);
        registry.refresh(&duplicate);
        let (new, ids) = campaign_with(&[("DM", "new")]);

        // Act
        registry.refresh(&new);

        // Assert
        assert!(!registry.is_degraded());
        assert!(registry.index().lookup(&hash_token("old")).is_none());
        assert!(registry.admits(&hash_token("new"), ids[0]));
    }

    #[test]
    fn a_failed_refresh_keeps_the_old_index_and_refuses_every_token() {
        // Arrange
        let (old, ids) = campaign_with(&[("DM", "old")]);
        let registry = Registry::new(AuthIndex::build(&old).expect("indexable"));
        let (duplicate, _) = campaign_with(&[("DM", "same"), ("Alex", "same")]);

        // Act
        registry.refresh(&duplicate);

        // Assert
        assert!(registry.is_degraded());
        assert!(registry.index().lookup(&hash_token("old")).is_some());
        assert!(!registry.admits(&hash_token("old"), ids[0]));
    }

    #[test]
    fn a_token_is_admitted_only_for_its_own_seat() {
        // Arrange
        let (campaign, ids) = campaign_with(&[("DM", "dm"), ("Alex", "alex")]);
        let registry = Registry::new(AuthIndex::build(&campaign).expect("indexable"));

        // Act
        let own = registry.admits(&hash_token("alex"), ids[1]);
        let other = registry.admits(&hash_token("alex"), ids[0]);
        let unknown = registry.admits(&hash_token("nobody"), ids[1]);

        // Assert
        assert!(own);
        assert!(!other);
        assert!(!unknown);
    }
}
