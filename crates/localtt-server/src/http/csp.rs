//! The Content-Security-Policy of the browser shell.
//!
//! The client starts from a script that Trunk writes into `index.html`. The
//! policy names that script by its hash, so no other inline script runs. The
//! file is read again for every page load: a client built while the server
//! runs brings another script.

use std::{path::PathBuf, sync::Arc};

use axum::{
    extract::{Request, State},
    http::{
        HeaderValue,
        header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE},
    },
    middleware::Next,
    response::Response,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use sha2::{Digest, Sha256};

use super::ApiState;

/// What the policy of a response depends on.
#[derive(Clone)]
pub(super) struct Policy {
    index: Arc<PathBuf>,
    connect: Arc<str>,
}

impl Policy {
    /// The policy for the shell in `index` and every enabled WebSocket origin.
    pub(super) fn new(index: PathBuf, state: &ApiState) -> Self {
        let mut connect = String::from("'self' ws://127.0.0.1:* ws://localhost:* ws://[::1]:*");
        for host in state.lan.connect_hosts() {
            connect.push_str(" ws://");
            connect.push_str(&host);
            connect.push_str(":*");
        }
        Self {
            index: Arc::new(index),
            connect: connect.into(),
        }
    }

    /// The header for a page with the inline scripts of `html`.
    pub(super) fn header(&self, html: &str) -> HeaderValue {
        let hashes: String = inline_scripts(html)
            .map(|script| {
                let digest = Sha256::digest(script.replace("\r\n", "\n"));
                format!(" 'sha256-{}'", BASE64_STANDARD.encode(digest))
            })
            .collect();
        let connect = &self.connect;
        HeaderValue::from_str(&format!(
            "default-src 'self'; script-src 'self'{hashes} \
             'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; \
             font-src 'self'; connect-src {connect}; base-uri 'none'; \
             form-action 'self'; frame-ancestors 'none'"
        ))
        .expect("the generated CSP is a valid header value")
    }
}

/// Sets the policy on a response. Only a page needs the hashes.
pub(super) async fn protect(
    State(policy): State<Policy>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let is_page = response
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    let html = if is_page {
        // Without the file there is no script to allow either.
        tokio::fs::read_to_string(policy.index.as_path())
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    response
        .headers_mut()
        .insert(CONTENT_SECURITY_POLICY, policy.header(&html));
    response
}

/// The text of every script in `html` that is not a link to a file.
fn inline_scripts(html: &str) -> impl Iterator<Item = &str> {
    html.split("<script").skip(1).filter_map(|rest| {
        let (attributes, rest) = rest.split_once('>')?;
        let (script, _) = rest.split_once("</script>")?;
        let linked = attributes
            .split_ascii_whitespace()
            .any(|attribute| attribute.starts_with("src="));
        (!linked).then_some(script)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_scripts_in_the_page_are_hashed() {
        let html = "<head><script src=\"/a.js\"></script>\
                    <script type=\"module\">\nstart();\n</script>\
                    <script>more()</script></head><p>text</p>";

        assert_eq!(
            inline_scripts(html).collect::<Vec<_>>(),
            ["\nstart();\n", "more()"]
        );
        assert_eq!(inline_scripts("<p>no scripts</p>").count(), 0);
        assert_eq!(inline_scripts("<script>never closed").count(), 0);
    }

    #[test]
    fn a_script_is_named_by_the_hash_browsers_calculate() {
        let policy = Policy {
            index: Arc::new(PathBuf::new()),
            connect: "'self'".into(),
        };
        let header = |html: &str| {
            let header = policy.header(html);
            header.to_str().expect("the CSP is text").to_owned()
        };

        // The example of the CSP specification.
        let page = header("<script>alert('Hello, world.');</script>");
        assert!(
            page.contains("'sha256-qznLcsROx4GACP2dm0UCKCzCG+HiZ1guq6ZZDob/Tng='"),
            "{page}"
        );
        assert!(!page.contains("unsafe-inline"));
        assert!(header("").contains("script-src 'self' 'wasm-unsafe-eval'"));
        assert_eq!(
            header("<script>a\r\nb</script>"),
            header("<script>a\nb</script>"),
            "browsers read both line ends as one"
        );
    }
}
