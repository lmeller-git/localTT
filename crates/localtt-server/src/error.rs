//! The server's failure type (`docs/architecture.md` section 6).

use localtt_adapter::store::FileFault;
use localtt_engine::{content::ContentFault, error::EngineError, ports::store::StoreFault};
use thiserror::Error;

use crate::protocol::{ErrorCode, ErrorResponse, HttpStatus};

/// Failure of one `AppHandle` call.
///
/// Diagnostic store/content messages are deliberately not user-facing; the
/// HTTP adapter maps variants to stable codes and statuses (F6).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AppError {
    /// The engine refused the command or read.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The store failed; its diagnostic message must not be forwarded.
    #[error(transparent)]
    Store(#[from] StoreFault),
    /// A reference source failed.
    #[error(transparent)]
    Content(#[from] ContentFault),
    /// A blocking content read failed to join or panicked.
    #[error("the content reader stopped unexpectedly")]
    ContentTask,
    /// An attached file could not be stored or read.
    #[error(transparent)]
    File(#[from] FileFault),
    /// This session has no place to keep files.
    #[error("this session keeps no files")]
    NoFiles,
    /// The actor thread is gone; the session is over.
    #[error("the server actor is gone")]
    ActorGone,
    /// The credential stopped resolving before the actor handled the request.
    #[error("the credential is no longer valid")]
    Unauthorized,
}

impl From<AppError> for ErrorResponse {
    #[inline]
    fn from(error: AppError) -> Self {
        Self::from(&error)
    }
}

impl From<&AppError> for ErrorResponse {
    #[inline]
    fn from(error: &AppError) -> Self {
        match error {
            AppError::Engine(error) => Self::from_engine(error),
            AppError::Store(error) => Self::from_store(error),
            AppError::Content(error) => Self::from_content(error),
            AppError::ContentTask => {
                Self::new(HttpStatus::ServiceUnavailable, ErrorCode::ContentTaskFailed)
            }
            AppError::File(FileFault::Full { .. }) => {
                Self::new(HttpStatus::PayloadTooLarge, ErrorCode::FilesFull)
            }
            AppError::File(_) | AppError::NoFiles => {
                Self::new(HttpStatus::ServiceUnavailable, ErrorCode::StoreUnavailable)
            }
            AppError::ActorGone => Self::new(HttpStatus::ServiceUnavailable, ErrorCode::ActorGone),
            AppError::Unauthorized => Self::unauthorized(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AppError, FileFault};
    use crate::protocol::{ErrorCode, ErrorResponse, HttpStatus};

    #[test]
    fn app_only_failures_map_to_stable_codes() {
        let task = ErrorResponse::from(&AppError::ContentTask);
        assert_eq!(task.status, HttpStatus::ServiceUnavailable);
        assert_eq!(task.body.code, ErrorCode::ContentTaskFailed);

        let gone = ErrorResponse::from(&AppError::ActorGone);
        assert_eq!(gone.status, HttpStatus::ServiceUnavailable);
        assert_eq!(gone.body.code, ErrorCode::ActorGone);

        let full = ErrorResponse::from(&AppError::File(FileFault::Full { limit: 1 }));
        assert_eq!(full.status, HttpStatus::PayloadTooLarge);
        assert_eq!(full.body.code, ErrorCode::FilesFull);

        let stale = ErrorResponse::from(&AppError::Unauthorized);
        assert_eq!(stale.status, HttpStatus::Unauthorized);
        assert_eq!(stale.body.code, ErrorCode::Unauthorized);
    }
}
