//! The latest tool calls, for whoever debugs an agent.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use localtt_core::types::PlayerId;
use rmcp::{
    ErrorData,
    model::{CallToolRequestParams, CallToolResponse},
};

use crate::{compose::wall_clock, protocol::ToolCallDto};

/// How many calls are kept.
const KEPT: usize = 200;

/// The longest arguments and the longest answer that are kept, in characters.
const LONGEST: usize = 4_000;

/// The latest calls, in memory only. It keeps none unless it is told to.
#[derive(Clone, Debug, Default)]
pub(crate) struct CallLog {
    calls: Option<Arc<Mutex<VecDeque<ToolCallDto>>>>,
}

/// A call that has no answer yet.
pub(super) struct Begun {
    call: ToolCallDto,
    since: Instant,
}

impl CallLog {
    /// A log that keeps calls if `diagnostics` are on.
    pub(crate) fn new(diagnostics: bool) -> Self {
        Self {
            calls: diagnostics.then(Arc::default),
        }
    }

    /// The calls that are kept, oldest first.
    pub(crate) fn latest(&self) -> Vec<ToolCallDto> {
        let calls = self.calls.as_ref().map(|calls| lock(calls));
        calls
            .iter()
            .flat_map(|calls| calls.iter().cloned())
            .collect()
    }

    /// Notes what `player` asks for.
    pub(super) fn begin(&self, player: PlayerId, request: &CallToolRequestParams) -> Option<Begun> {
        self.calls.as_ref()?;
        let arguments = request.arguments.as_ref();
        let arguments = arguments.map_or_else(String::new, |arguments| {
            serde_json::to_string(arguments).unwrap_or_default()
        });
        Some(Begun {
            call: ToolCallDto {
                at: wall_clock(),
                player,
                tool: cut(&request.name),
                arguments: cut(&arguments),
                answer: String::new(),
                failed: false,
                took_ms: 0,
            },
            since: Instant::now(),
        })
    }

    /// Keeps a call with what became of it.
    pub(super) fn finish(
        &self,
        begun: Option<Begun>,
        result: &Result<CallToolResponse, ErrorData>,
    ) {
        let (Some(calls), Some(Begun { mut call, since })) = (&self.calls, begun) else {
            return;
        };
        call.took_ms = u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
        (call.answer, call.failed) = match result {
            Ok(CallToolResponse::Complete(result)) => {
                let texts = result.content.iter().filter_map(|block| block.as_text());
                let texts: Vec<_> = texts.map(|text| text.text.as_str()).collect();
                (cut(&texts.join("\n")), result.is_error == Some(true))
            }
            Ok(_) => (String::new(), false),
            Err(error) => (cut(&error.message), true),
        };
        let mut calls = lock(calls);
        if calls.len() >= KEPT {
            calls.pop_front();
        }
        calls.push_back(call);
    }
}

fn lock(calls: &Mutex<VecDeque<ToolCallDto>>) -> MutexGuard<'_, VecDeque<ToolCallDto>> {
    calls.lock().expect("no call panics while it is noted")
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use rmcp::model::{CallToolResult, ContentBlock};

    use super::*;

    fn call(log: &CallLog, tool: String, answer: Result<&str, &str>) {
        let begun = log.begin(PlayerId::new(), &CallToolRequestParams::new(tool));
        let text = |text: &str| vec![ContentBlock::text(text)];
        let result = match answer {
            Ok(answer) => CallToolResult::success(text(answer)),
            Err(mistake) => CallToolResult::error(text(mistake)),
        };
        log.finish(begun, &Ok(result.into()));
    }

    #[test]
    fn the_latest_calls_are_kept_and_long_answers_cut() {
        let log = CallLog::new(true);
        for number in 0..=KEPT {
            call(&log, format!("tool {number}"), Ok("fine"));
        }
        call(&log, "last".to_owned(), Err(&"\u{fc}".repeat(LONGEST + 1)));

        let calls = log.latest();

        assert_eq!(calls.len(), KEPT);
        assert_eq!(calls[0].tool, "tool 2");
        assert_eq!((calls[0].answer.as_str(), calls[0].failed), ("fine", false));
        let last = &calls[KEPT - 1];
        assert!(last.failed && last.answer.ends_with("\u{fc}..."));
        assert_eq!(last.answer.chars().count(), LONGEST + 3);
    }

    #[test]
    fn nothing_is_kept_without_diagnostics() {
        let log = CallLog::new(false);

        call(&log, "look".to_owned(), Ok("fine"));

        assert!(log.latest().is_empty());
    }
}
