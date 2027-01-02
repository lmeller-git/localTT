//! The door for agents: an MCP server at `/mcp` (`RFC-0009-agents.md`).
//!
//! An agent has a seat like a person, and the login check of the API finds it.
//! A tool asks [`AppHandle`], as a route does, so the seat decides what an
//! agent sees and does.
//!
//! To add a tool, write a struct for the arguments and a function with
//! `#[tool]` in [`tools`]. Their doc comments are what the model reads. What a
//! model should know before it calls a tool is in the text files under
//! `instructions/`. A tool that changes nothing needs `read_only_hint = true`;
//! around every other one the server notes what is news for the seat ([`news`]).

use axum::{
    Extension,
    extract::{Request, State},
    http::request::Parts,
    middleware::Next,
    response::{IntoResponse, Response},
};
use localtt_core::types::{PlayerId, Role, TokenHash};
use localtt_engine::{commands::Command, error::EngineError};
use rmcp::{
    ErrorData,
    RoleServer,
    ServerHandler,
    handler::server::{
        common::FromContextPart,
        router::tool::ToolRouter,
        tool::{IntoCallToolResult, ToolCallContext},
    },
    model::{
        CallToolRequestParams,
        CallToolResponse,
        CallToolResult,
        ContentBlock,
        DiscoverResult,
        Implementation,
        InitializeRequestParams,
        InitializeResult,
        ServerCapabilities,
        ServerConfig,
    },
    service::RequestContext,
    tool_handler,
    transport::streamable_http_server::{
        StreamableHttpServerConfig,
        StreamableHttpService,
        session::never::NeverSessionManager,
    },
};
use serde::Serialize;

use crate::{
    app::AppHandle,
    error::AppError,
    http::{ErrorResponse, MAX_BODY_BYTES},
    identity::{Credential, Viewer},
};

mod acting;
mod calls;
mod names;
mod news;
mod owed;
#[cfg(test)]
mod testing;
mod tools;

pub(crate) use calls::CallLog;
use news::Memory;

/// Where the server answers.
pub(crate) const MCP_ROUTE: &str = "/mcp";

/// What an agent reads when its arguments do not fit.
const OUT_OF_DATE: &str = "If your list of tools says something else, it is out of date: tell \
                           whoever runs you to connect again.";

/// The table as agents reach it.
#[derive(Clone)]
pub(crate) struct Table {
    app: AppHandle,
    calls: CallLog,
    memory: Memory,
    tools: ToolRouter<Self>,
}

impl Table {
    /// Builds the service for [`MCP_ROUTE`]. It has to be behind the login check.
    ///
    /// `hosts` are the names of this machine besides loopback.
    pub(crate) fn service(
        app: AppHandle,
        calls: CallLog,
        hosts: Vec<String>,
    ) -> StreamableHttpService<Self, NeverSessionManager> {
        let table = Self {
            app,
            calls,
            memory: Memory::default(),
            tools: Self::look_tools()
                + Self::wait_tools()
                + Self::chat_tools()
                + Self::roll_tools()
                + Self::check_tools()
                + Self::use_tools()
                + Self::change_hp_tools()
                + Self::give_tools()
                + Self::attack_tools()
                + Self::cast_tools()
                + Self::answer_tools()
                + Self::end_turn_tools()
                + Self::spend_turn_tools()
                + Self::level_up_tools()
                + Self::create_character_tools()
                + Self::read_entry_tools()
                + Self::search_ref_tools(),
        };
        let mut config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_max_request_body_bytes(MAX_BODY_BYTES);
        config.allowed_hosts.extend(hosts);
        StreamableHttpService::new(move || Ok(table.clone()), Default::default(), config)
    }
}

/// Marks the seat of whoever comes through the door as an agent's.
pub(crate) async fn mark_agent(
    State(app): State<AppHandle>,
    Extension(viewer): Extension<Viewer>,
    request: Request,
    next: Next,
) -> Response {
    match mark(&app, viewer.id).await {
        Ok(()) => next.run(request).await,
        Err(error) => ErrorResponse::from(error).into_response(),
    }
}

async fn mark(app: &AppHandle, player: PlayerId) -> Result<(), AppError> {
    let roster = app.campaign(player).await?.roster;
    if roster.iter().any(|seat| seat.id == player && seat.agent) {
        return Ok(());
    }
    let agent = true;
    app.execute(player, Command::MarkAgent { player, agent })
        .await?;
    Ok(())
}

/// The seat that a call comes from, as the login check found it.
#[derive(Clone)]
struct Seat {
    id: PlayerId,
    role: Role,
    token_hash: TokenHash,
}

impl Seat {
    fn of(context: &RequestContext<RoleServer>) -> Result<Self, ErrorData> {
        let parts = context.extensions.get::<Parts>();
        let credential = parts.and_then(|parts| parts.extensions.get::<Credential>());
        let Some(Credential { viewer, token_hash }) = credential else {
            return Err(ErrorData::internal_error("the call has no seat", None));
        };
        Ok(Self {
            id: viewer.id,
            role: viewer.role,
            token_hash: token_hash.clone(),
        })
    }

    /// What the agent is told before it calls a tool.
    fn instructions(&self) -> String {
        let role = match self.role {
            Role::Dm => include_str!("instructions/dm.md"),
            Role::Player => include_str!("instructions/player.md"),
        };
        format!("{}\n{role}", include_str!("instructions/everyone.md"))
    }
}

impl FromContextPart<ToolCallContext<'_, Table>> for Seat {
    fn from_context_part(context: &mut ToolCallContext<'_, Table>) -> Result<Self, ErrorData> {
        Self::of(context.request_context())
    }
}

/// What a tool answers.
type Reply<T> = Result<Answer<T>, Mistake>;

/// An answer that the model reads as JSON.
struct Answer<T>(T);

impl<T: Serialize> IntoCallToolResult for Answer<T> {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        let value = serde_json::to_value(self.0);
        let value = value.map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        Ok(CallToolResult::structured(value).into())
    }
}

/// A sentence that tells the model what is wrong, so that it can do better.
#[derive(Debug, PartialEq, Eq)]
struct Mistake(String);

impl IntoCallToolResult for Mistake {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        Ok(CallToolResult::error(vec![ContentBlock::text(self.0)]).into())
    }
}

impl From<AppError> for Mistake {
    fn from(error: AppError) -> Self {
        Self(match error {
            AppError::Engine(EngineError::Unauthorized { .. }) => {
                "Your seat may not do that.".to_owned()
            }
            AppError::Engine(
                error @ (EngineError::Malformed { .. }
                | EngineError::TooLarge { .. }
                | EngineError::NotFound { .. }
                | EngineError::PlayerNotFound { .. }),
            ) => format!("That did not work: {error}."),
            error => {
                tracing::warn!(%error, "a tool failed");
                "The server could not do that. Tell the people at the table.".to_owned()
            }
        })
    }
}

#[tool_handler(router = self.tools)]
impl ServerHandler for Table {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder().enable_tools().build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("localtt", env!("CARGO_PKG_VERSION")))
    }

    // Older clients ask for the instructions with `initialize` and newer ones
    // with `discover`.
    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        let mut result = self.negotiate_initialize(&request)?;
        result.instructions = Some(Seat::of(&context)?.instructions());
        context.peer.set_peer_info(request);
        Ok(result)
    }

    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        let versions = self.supported_protocol_versions().into_owned();
        let mut result = DiscoverResult::from_server_info(versions, self.get_info());
        result.instructions = Some(Seat::of(&context)?.instructions());
        Ok(result)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let seat = Seat::of(&context)?;
        let call = self.calls.begin(seat.id, &request);
        let result = self.answer(&seat, request, context).await;
        self.calls.finish(call, &result);
        result
    }
}

impl Table {
    /// Runs a tool and keeps track of what the seat knows. What a tool changes
    /// that does not say it only reads is no news to whoever called it.
    async fn answer(
        &self,
        seat: &Seat,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let tool = self.tools.get(&request.name);
        let hints = tool.and_then(|tool| tool.annotations.as_ref());
        let acts = tool.is_some() && hints.and_then(|hints| hints.read_only_hint) != Some(true);
        let ready = async {
            self.meet(seat).await?;
            if acts {
                self.before_acting(seat).await?;
            }
            Ok::<_, Mistake>(())
        };
        if let Err(mistake) = ready.await {
            return mistake.into_call_tool_result();
        }
        let context = ToolCallContext::new(self, request, context);
        let result = self.tools.call(context).await.map(with_hint);
        if acts && let Err(Mistake(reason)) = self.after_acting(seat).await {
            // The tool did its work. At worst its own change is told as news.
            tracing::warn!(%reason, "a seat was not looked at after it acted");
        }
        result
    }
}

/// Explains arguments that do not fit. A client reads the tools when it
/// connects, and some never again, also when this server is a newer one.
fn with_hint(response: CallToolResponse) -> CallToolResponse {
    let CallToolResponse::Complete(result) = &response else {
        return response;
    };
    let text = result.content.first().and_then(|block| block.as_text());
    match text {
        Some(text) if text.text.starts_with("failed to deserialize parameters") => {
            let text = format!("{}. {OUT_OF_DATE}", text.text);
            CallToolResult::error(vec![ContentBlock::text(text)]).into()
        }
        _ => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_of_the_server_is_not_spelled_out() {
        let Mistake(told) = AppError::Pack(std::io::Error::other("/home/dana/secret")).into();

        assert!(told.contains("The server could not do that"));
        assert!(!told.contains("secret"));
    }
}
