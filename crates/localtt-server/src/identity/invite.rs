//! Player invites: minting a token for a seat and building the link that
//! carries it.
//!
//! The raw token exists only inside these functions and the returned link; the
//! roster stores its hash.

use std::net::{IpAddr, SocketAddr};

use localtt_core::types::PlayerId;
use localtt_engine::commands::Command;

use super::token::ServerToken;
use crate::{app::AppHandle, error::AppError, net::LanAccess, protocol::InviteDto};

/// Where an invite link should point: the LAN settings, the bound listener and
/// what the inviting request revealed about how the DM reached the server.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InviteSite<'a> {
    /// The pinned host and interface addresses.
    pub(crate) lan: &'a LanAccess,
    /// The bound listener address.
    pub(crate) bound: SocketAddr,
    /// The request's `Origin`, only when the origin policy allows it.
    pub(crate) origin: Option<&'a str>,
    /// The request's `Host` header.
    pub(crate) host: Option<&'a str>,
}

impl InviteSite<'_> {
    /// The invite base, in preference order: the pinned LAN host, an allowed
    /// non-loopback request origin, a non-loopback `Host` header, the first
    /// LAN address, then loopback.
    fn base(&self) -> String {
        self.lan
            .host()
            .map(|host| format!("http://{host}"))
            .or_else(|| self.origin.and_then(origin_base))
            .or_else(|| self.host.and_then(host_base))
            .or_else(|| {
                self.lan
                    .ips()
                    .first()
                    .map(|ip| format!("http://{}", SocketAddr::new(*ip, self.bound.port())))
            })
            .unwrap_or_else(|| loopback_base(self.bound))
    }

    fn url(&self, token: &ServerToken) -> String {
        format!("{}/#token={}", self.base(), token.expose())
    }
}

/// Adds a player seat with a fresh invite token.
///
/// # Errors
///
/// Propagates the engine refusal or an actor failure.
pub(crate) async fn create_invite(
    app: &AppHandle,
    dm: PlayerId,
    display_name: String,
    site: &InviteSite<'_>,
) -> Result<InviteDto, AppError> {
    let player = PlayerId::new();
    let token = ServerToken::generate();
    app.execute(
        dm,
        Command::AddPlayer {
            id: player,
            display_name,
            token_hash: Some(token.hash()),
        },
    )
    .await?;
    Ok(InviteDto {
        player,
        invite_url: site.url(&token),
    })
}

/// Replaces a player's invite token; the previous token stops working.
///
/// # Errors
///
/// Propagates the engine refusal or an actor failure.
pub(crate) async fn reissue_invite(
    app: &AppHandle,
    dm: PlayerId,
    player: PlayerId,
    site: &InviteSite<'_>,
) -> Result<InviteDto, AppError> {
    let token = ServerToken::generate();
    app.execute(
        dm,
        Command::SetPlayerToken {
            player,
            token_hash: Some(token.hash()),
        },
    )
    .await?;
    Ok(InviteDto {
        player,
        invite_url: site.url(&token),
    })
}

/// Clears a player's invite token.
///
/// # Errors
///
/// Propagates the engine refusal or an actor failure.
pub(crate) async fn revoke_invite(
    app: &AppHandle,
    dm: PlayerId,
    player: PlayerId,
) -> Result<(), AppError> {
    app.execute(
        dm,
        Command::SetPlayerToken {
            player,
            token_hash: None,
        },
    )
    .await?;
    Ok(())
}

fn origin_base(origin: &str) -> Option<String> {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))?;
    let host = rest.split('/').next()?;
    (!is_loopback_host(host)).then(|| origin.trim_end_matches('/').to_owned())
}

fn host_base(host: &str) -> Option<String> {
    let host = host.trim();
    if host.is_empty() || host.chars().any(char::is_whitespace) || is_loopback_host(host) {
        return None;
    }
    Some(format!("http://{host}"))
}

fn is_loopback_host(host: &str) -> bool {
    if let Some(ip) = host_ip(host) {
        return ip.is_loopback() || ip.is_unspecified();
    }
    let name = host.split(':').next().unwrap_or(host);
    name.eq_ignore_ascii_case("localhost")
}

fn host_ip(host: &str) -> Option<IpAddr> {
    if let Some(rest) = host.strip_prefix('[') {
        let (ip, _) = rest.split_once(']')?;
        return ip.parse().ok();
    }
    host.parse()
        .ok()
        .or_else(|| host.rsplit_once(':').and_then(|(ip, _)| ip.parse().ok()))
}

fn loopback_base(bound: SocketAddr) -> String {
    let address = if bound.ip().is_unspecified() {
        if bound.is_ipv6() {
            format!("[::1]:{}", bound.port())
        } else {
            format!("127.0.0.1:{}", bound.port())
        }
    } else {
        bound.to_string()
    };
    format!("http://{address}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound() -> SocketAddr {
        "0.0.0.0:8787".parse().expect("a socket address")
    }

    fn site<'a>(
        lan: &'a LanAccess,
        origin: Option<&'a str>,
        host: Option<&'a str>,
    ) -> InviteSite<'a> {
        InviteSite {
            lan,
            bound: bound(),
            origin,
            host,
        }
    }

    #[test]
    fn the_pinned_lan_host_wins_over_everything() {
        let lan = LanAccess::new(
            Some("tt.local:8787".to_owned()),
            ["192.168.1.5".parse().expect("an IP address")],
        );
        let site = site(&lan, Some("http://10.0.0.9:8787"), Some("10.0.0.9:8787"));
        assert_eq!(site.base(), "http://tt.local:8787");
    }

    #[test]
    fn an_allowed_non_loopback_origin_beats_the_host_header() {
        let lan = LanAccess::default();
        let site = site(&lan, Some("http://10.0.0.9:8787/"), Some("10.0.0.7:8787"));
        assert_eq!(site.base(), "http://10.0.0.9:8787");
    }

    #[test]
    fn loopback_origins_and_hosts_are_skipped() {
        let lan = LanAccess::new(None, ["192.168.1.5".parse().expect("an IP address")]);
        let site = site(&lan, Some("http://localhost:8787"), Some("[::1]:8787"));
        assert_eq!(site.base(), "http://192.168.1.5:8787");
    }

    #[test]
    fn a_non_loopback_host_header_beats_the_first_lan_address() {
        let lan = LanAccess::new(None, ["192.168.1.5".parse().expect("an IP address")]);
        let site = site(&lan, None, Some("tt.example:8787"));
        assert_eq!(site.base(), "http://tt.example:8787");
    }

    #[test]
    fn without_hints_the_base_falls_back_to_loopback() {
        let lan = LanAccess::default();
        assert_eq!(site(&lan, None, None).base(), "http://127.0.0.1:8787");
        let v6 = InviteSite {
            lan: &lan,
            bound: "[::]:8787".parse().expect("a socket address"),
            origin: None,
            host: None,
        };
        assert_eq!(v6.base(), "http://[::1]:8787");
    }

    #[test]
    fn the_link_carries_the_token_in_the_fragment() {
        let lan = LanAccess::default();
        let token = ServerToken::from_secret("secret");
        assert_eq!(
            site(&lan, None, None).url(&token),
            "http://127.0.0.1:8787/#token=secret"
        );
    }
}
