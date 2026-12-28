//! Minimal authenticated JSON client for the browser shell.
//!
//! `send` is the one place that differs in the character builder (feature
//! `builder`): there the page answers instead of a server.

#[cfg(not(feature = "builder"))]
use gloo_net::http::Request;
use gloo_net::http::Response;
#[cfg(feature = "builder")]
use js_sys::Uint8Array;
use localtt_protocol::{
    ErrorBody,
    ErrorCode,
    endpoint::{Endpoint, Method},
};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
#[cfg(feature = "builder")]
use web_sys::ResponseInit;
use web_sys::{Blob, File, Url};

const REQUEST_ID_HEADER: &str = "x-request-id";

/// A request, status or decoding failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WebError {
    /// The request could not be encoded.
    Encode(String),
    /// The request did not reach the server.
    Transport(String),
    /// The server rejected the request.
    Status {
        /// HTTP status.
        status: u16,
        /// Stable error code, when the body was parseable.
        code: Option<ErrorCode>,
        /// Server correlation id, when the response carried one.
        request_id: Option<String>,
    },
    /// The body did not match the protocol DTO.
    Decode {
        /// The decoding failure.
        message: String,
        /// Server correlation id, when the response carried one.
        request_id: Option<String>,
    },
}

impl WebError {
    /// The notice that ends a browser session, when the failure means the
    /// credential is no longer usable.
    ///
    /// A rejected token and an exhausted authentication window both leave the
    /// client retrying with a credential the server will not accept, which
    /// keeps the rate limit tripped. Everything else is shown without signing
    /// out.
    #[must_use]
    pub(crate) fn session_notice(&self) -> Option<&'static str> {
        match self {
            Self::Status { status: 401, .. } => {
                Some("the server rejected the token; enter a valid token")
            }
            Self::Status { status: 429, .. } => {
                Some("too many failed attempts; wait a minute, then connect again")
            }
            _ => None,
        }
    }
}

impl std::fmt::Display for WebError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Encode(message) => write!(formatter, "cannot encode the request: {message}"),
            Self::Transport(message) => write!(formatter, "cannot reach the server: {message}"),
            Self::Status {
                status,
                code,
                request_id,
            } => {
                if let Some(reason) = code.and_then(plain_reason) {
                    return formatter.write_str(reason);
                }
                let code = code.map_or_else(|| "unknown".to_owned(), error_code_text);
                match *status {
                    401 => write!(formatter, "the token was rejected ({code})")?,
                    403 => write!(formatter, "that request is not allowed ({code})")?,
                    404 => write!(formatter, "the requested item was not found ({code})")?,
                    409 => write!(
                        formatter,
                        "the item changed; refresh and try again ({code})"
                    )?,
                    413 => write!(formatter, "that is too large ({code})")?,
                    429 => write!(
                        formatter,
                        "too many failed authentication attempts ({code})"
                    )?,
                    _ => write!(formatter, "request failed with HTTP {status} ({code})")?,
                }
                write_request_id(formatter, request_id)?;
                Ok(())
            }
            Self::Decode {
                message,
                request_id,
            } => {
                write!(formatter, "the server response was unexpected: {message}")?;
                write_request_id(formatter, request_id)?;
                Ok(())
            }
        }
    }
}

/// What a request carries.
enum Payload<'a> {
    Nothing,
    Json(String),
    File(&'a File),
}

impl Payload<'_> {
    fn json<B: Serialize + ?Sized>(body: &B) -> Result<Self, WebError> {
        serde_json::to_string(body)
            .map(Self::Json)
            .map_err(|error| WebError::Encode(error.to_string()))
    }
}

/// Sends an authenticated request to the server.
#[cfg(not(feature = "builder"))]
async fn send(
    method: Method,
    path: &str,
    token: &str,
    payload: Payload<'_>,
) -> Result<Response, WebError> {
    let request = match method {
        Method::Get => Request::get(path),
        Method::Post => Request::post(path),
        Method::Delete => Request::delete(path),
    }
    .header("Authorization", &format!("Bearer {token}"));
    let sent = match payload {
        Payload::Nothing => request.send().await,
        Payload::Json(body) => {
            let request = request
                .header("Content-Type", "application/json")
                .body(body)
                .map_err(|error| WebError::Encode(error.to_string()))?;
            request.send().await
        }
        Payload::File(file) => {
            let request = request
                .header("Content-Type", "application/octet-stream")
                .body(JsValue::from(file))
                .map_err(|error| WebError::Encode(error.to_string()))?;
            request.send().await
        }
    };
    sent.map_err(|error| WebError::Transport(error.to_string()))
}

/// Asks the rules inside this page, which answer like the server.
#[cfg(feature = "builder")]
async fn send(
    method: Method,
    path: &str,
    _token: &str,
    payload: Payload<'_>,
) -> Result<Response, WebError> {
    let failed = |_: JsValue| WebError::Transport("the page could not answer".to_owned());
    let body = match payload {
        Payload::Nothing => Vec::new(),
        Payload::Json(body) => body.into_bytes(),
        Payload::File(file) => {
            let bytes = JsFuture::from(file.array_buffer()).await.map_err(failed)?;
            Uint8Array::new(&bytes).to_vec()
        }
    };
    let (status, answer) = match crate::builder::with(|builder| builder.answer(method, path, &body))
    {
        Ok(answer) => (200, answer),
        Err(refusal) => {
            let body = serde_json::to_vec(&refusal.body);
            let body = body.map_err(|error| WebError::Encode(error.to_string()))?;
            (refusal.status.as_u16(), body)
        }
    };
    let init = ResponseInit::new();
    init.set_status(status);
    let answer = Uint8Array::from(answer.as_slice());
    web_sys::Response::new_with_opt_js_u8_array_and_init(Some(&answer), &init)
        .map(Response::from)
        .map_err(failed)
}

/// GETs one endpoint at `path` (its route, or the marker's `path` builder).
pub(crate) async fn get<E>(path: &str, token: &str) -> Result<E::Response, WebError>
where
    E: Endpoint<Request = ()>,
    E::Response: DeserializeOwned,
{
    debug_assert_eq!(E::METHOD, Method::Get);
    decode(send(E::METHOD, path, token, Payload::Nothing).await?).await
}

/// POSTs `body` to one endpoint and decodes its response.
pub(crate) async fn post<E>(
    path: &str,
    token: &str,
    body: &E::Request,
) -> Result<E::Response, WebError>
where
    E: Endpoint,
    E::Request: Serialize,
    E::Response: DeserializeOwned,
{
    debug_assert_eq!(E::METHOD, Method::Post);
    decode(send(E::METHOD, path, token, Payload::json(body)?).await?).await
}

/// POSTs no body to an endpoint that answers with an empty success.
pub(crate) async fn post_empty<E>(path: &str, token: &str) -> Result<(), WebError>
where
    E: Endpoint<Request = (), Response = ()>,
{
    debug_assert_eq!(E::METHOD, Method::Post);
    expect_empty(send(E::METHOD, path, token, Payload::Nothing).await?).await
}

/// POSTs no body to an endpoint and decodes its response.
pub(crate) async fn post_action<E>(path: &str, token: &str) -> Result<E::Response, WebError>
where
    E: Endpoint<Request = ()>,
    E::Response: DeserializeOwned,
{
    debug_assert_eq!(E::METHOD, Method::Post);
    decode(send(E::METHOD, path, token, Payload::Nothing).await?).await
}

/// DELETEs one endpoint that answers with an empty success.
pub(crate) async fn delete<E>(path: &str, token: &str) -> Result<(), WebError>
where
    E: Endpoint<Request = (), Response = ()>,
{
    debug_assert_eq!(E::METHOD, Method::Delete);
    expect_empty(send(E::METHOD, path, token, Payload::Nothing).await?).await
}

/// The address of a loaded file inside this page, freed when it is dropped.
#[derive(Debug)]
pub(crate) struct FileUrl(String);

impl FileUrl {
    /// The address, for a picture or a download.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for FileUrl {
    fn drop(&mut self) {
        let _ = Url::revoke_object_url(&self.0);
    }
}

/// POSTs a file as it is and decodes the answer.
pub(crate) async fn upload<T: DeserializeOwned>(
    path: &str,
    token: &str,
    file: &File,
) -> Result<T, WebError> {
    let response = send(Method::Post, path, token, Payload::File(file)).await?;
    decode(response).await
}

/// GETs the text of a file.
pub(crate) async fn file_text(path: &str, token: &str) -> Result<String, WebError> {
    let (_, text, _) = read(file_response(path, token).await?).await?;
    Ok(text)
}

async fn file_response(path: &str, token: &str) -> Result<Response, WebError> {
    let response = send(Method::Get, path, token, Payload::Nothing).await?;
    if response.status() >= 400 {
        let (status, text, request_id) = read(response).await?;
        return Err(status_error(status, &text, request_id));
    }
    Ok(response)
}

/// GETs a file and gives it an address that a page element can use.
pub(crate) async fn file(path: &str, token: &str) -> Result<FileUrl, WebError> {
    let response = file_response(path, token).await?;
    let failed = |_: JsValue| WebError::Transport("the file did not arrive".to_owned());
    let response: web_sys::Response = response.into();
    let body = response.blob().map_err(failed)?;
    let body = JsFuture::from(body).await.map_err(failed)?;
    let body: Blob = body.unchecked_into();
    let url = Url::create_object_url_with_blob(&body).map_err(failed)?;
    Ok(FileUrl(url))
}

/// Reads a response that carries no body on success.
async fn expect_empty(response: Response) -> Result<(), WebError> {
    let (status, text, request_id) = read(response).await?;
    if status >= 400 {
        return Err(status_error(status, &text, request_id));
    }
    Ok(())
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, WebError> {
    let (status, text, request_id) = read(response).await?;
    if status >= 400 {
        return Err(status_error(status, &text, request_id));
    }
    serde_json::from_str(&text).map_err(|error| WebError::Decode {
        message: error.to_string(),
        request_id,
    })
}

async fn read(response: Response) -> Result<(u16, String, Option<String>), WebError> {
    let status = response.status();
    let request_id = response.headers().get(REQUEST_ID_HEADER);
    let text = response
        .text()
        .await
        .map_err(|error| WebError::Transport(error.to_string()))?;
    Ok((status, text, request_id))
}

fn status_error(status: u16, text: &str, request_id: Option<String>) -> WebError {
    let code = serde_json::from_str::<ErrorBody>(text)
        .ok()
        .map(|body| body.code);
    WebError::Status {
        status,
        code,
        request_id,
    }
}

fn write_request_id(
    formatter: &mut std::fmt::Formatter<'_>,
    request_id: &Option<String>,
) -> std::fmt::Result {
    if let Some(request_id) = request_id {
        write!(formatter, " [request {request_id}]")?;
    }
    Ok(())
}

/// What went wrong, for a code that says more than the HTTP status.
fn plain_reason(code: ErrorCode) -> Option<&'static str> {
    match code {
        ErrorCode::FilesFull => Some("this campaign has no room for more files"),
        ErrorCode::CharacterTooNew => {
            Some("a newer version of localtt made this PDF, and this one cannot read it")
        }
        ErrorCode::CharacterUnreadable => {
            Some("the character data in this PDF is damaged, or it holds several characters")
        }
        ErrorCode::StoreUnavailable if crate::BUILDER => Some(
            "this browser has no room left, so nothing changed; save a character as a PDF and \
             delete it here",
        ),
        _ => None,
    }
}

/// The error of a request that the rules inside this page refused.
#[cfg(feature = "builder")]
pub(crate) fn refused(refusal: &localtt_protocol::ErrorResponse) -> WebError {
    WebError::Status {
        status: refusal.status.as_u16(),
        code: Some(refusal.body.code),
        request_id: None,
    }
}

fn error_code_text(code: ErrorCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{code:?}").to_lowercase())
}

#[cfg(test)]
mod tests {
    use wasm_bindgen_test::wasm_bindgen_test;

    use super::{ErrorCode, WebError};

    fn status(status: u16) -> WebError {
        WebError::Status {
            status,
            code: None,
            request_id: None,
        }
    }

    #[wasm_bindgen_test]
    fn rejected_tokens_and_rate_limited_requests_end_the_session() {
        assert!(status(401).session_notice().is_some());
        assert!(status(429).session_notice().is_some());
        assert!(status(400).session_notice().is_none());
        assert!(status(403).session_notice().is_none());
        assert!(status(404).session_notice().is_none());
        assert!(status(409).session_notice().is_none());
        assert!(status(500).session_notice().is_none());
        assert!(
            WebError::Transport("down".to_owned())
                .session_notice()
                .is_none()
        );
    }

    #[wasm_bindgen_test]
    fn a_rate_limited_response_reads_as_authentication_failures() {
        let error = WebError::Status {
            status: 429,
            code: Some(ErrorCode::AuthRateLimited),
            request_id: Some("req-1".to_owned()),
        };
        assert_eq!(
            error.to_string(),
            "too many failed authentication attempts (auth_rate_limited) [request req-1]"
        );
    }

    #[wasm_bindgen_test]
    fn a_rejected_token_names_the_response_status() {
        let error = WebError::Status {
            status: 401,
            code: Some(ErrorCode::Unauthorized),
            request_id: None,
        };
        assert_eq!(error.to_string(), "the token was rejected (unauthorized)");
    }
}
