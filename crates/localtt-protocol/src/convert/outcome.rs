//! Conversions between the engine's `outcome` types and their DTOs.

use localtt_engine::{
    executor::Executed,
    services::{CommandOutcome, FeedPage},
};

use super::all;
use crate::{CommandOutcomeDto, EventDto, ExecutedDto, FeedPageDto, WarningDto};

impl From<Executed> for ExecutedDto {
    #[inline]
    fn from(executed: Executed) -> Self {
        Self {
            warnings: executed
                .warnings
                .into_iter()
                .map(WarningDto::from)
                .collect(),
            events: executed.events.into_iter().map(EventDto::from).collect(),
        }
    }
}

impl From<CommandOutcome> for CommandOutcomeDto {
    #[inline]
    fn from(outcome: CommandOutcome) -> Self {
        Self {
            executed: outcome.executed.into(),
            views: all(outcome.views),
            campaign: outcome.campaign.map(Into::into),
            feed: all(outcome.feed),
        }
    }
}

impl From<FeedPage> for FeedPageDto {
    #[inline]
    fn from(page: FeedPage) -> Self {
        Self {
            entries: all(page.entries),
            trimmed_before: page.trimmed_before,
        }
    }
}
