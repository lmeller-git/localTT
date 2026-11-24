//! Network addressing: LAN interface discovery, the pinned LAN host and the
//! bases that browser origins, the CSP and invite links are built from.
//!
//! [`LanAccess`] is the single description of "how other devices reach this
//! server". The HTTP adapter derives its allowed origins and CSP entries from
//! it, the roster routes derive invite links from it, and the startup banner
//! lists its bases, so the three cannot drift.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
};

use thiserror::Error;

/// Why LAN access could not be resolved.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum NetError {
    /// The interface scan failed.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The pinned LAN host is malformed.
    #[error("{0}")]
    Host(String),
}

/// How other devices reach this server: an optional pinned host and the
/// non-loopback interface addresses, in invite-preference order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanAccess {
    host: Option<String>,
    ips: Vec<IpAddr>,
}

impl LanAccess {
    /// Builds the access description from a pinned `host:port` and interface
    /// addresses. The host is used as given; see [`Self::detect`] for the
    /// normalizing path.
    #[must_use]
    #[inline]
    pub fn new(host: Option<String>, ips: impl IntoIterator<Item = IpAddr>) -> Self {
        Self {
            host,
            ips: ips.into_iter().collect(),
        }
    }

    /// LAN access for a listener with no LAN scan: only an explicitly bound
    /// non-loopback address is advertised.
    #[must_use]
    #[inline]
    pub fn for_bind(bind: SocketAddr) -> Self {
        let mut access = Self::default();
        access.prefer_bind(bind);
        access
    }

    /// Scans the host's interfaces and normalizes the pinned host.
    ///
    /// `host` takes `bind`'s port when it carries none. The default-route
    /// address is offered first, and an explicit non-loopback `bind` address
    /// before that.
    ///
    /// # Errors
    ///
    /// [`NetError::Io`] when the interface scan fails and [`NetError::Host`]
    /// when `host` is malformed.
    #[inline]
    pub fn detect(host: Option<&str>, bind: SocketAddr) -> Result<Self, NetError> {
        let mut ips = lan_addresses()?;
        if !bind.ip().is_loopback() && !bind.ip().is_unspecified() {
            prefer_address(&mut ips, Some(bind.ip()));
        }
        let host = host
            .map(|host| normalize_host(host, bind.port()))
            .transpose()
            .map_err(NetError::Host)?;
        Ok(Self { host, ips })
    }

    fn prefer_bind(&mut self, bind: SocketAddr) {
        if !bind.ip().is_loopback() && !bind.ip().is_unspecified() {
            prefer_address(&mut self.ips, Some(bind.ip()));
        }
    }

    /// The pinned `host:port`, when one was given.
    #[must_use]
    #[inline]
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The non-loopback interface addresses, preferred first.
    #[must_use]
    #[inline]
    pub fn ips(&self) -> &[IpAddr] {
        &self.ips
    }

    /// True when neither a pinned host nor an interface address is known.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.host.is_none() && self.ips.is_empty()
    }

    /// Adds `ip` when it is not already listed. Used for the address a
    /// listener actually bound.
    pub(crate) fn include(&mut self, ip: IpAddr) {
        if !self.ips.contains(&ip) {
            self.ips.push(ip);
        }
    }

    /// The `http://` bases other devices can use, in invite-preference order:
    /// the pinned host, then each interface address on `port`. Duplicates are
    /// dropped.
    #[must_use]
    #[inline]
    pub fn bases(&self, port: u16) -> Vec<String> {
        let mut bases = Vec::with_capacity(self.ips.len() + usize::from(self.host.is_some()));
        if let Some(host) = &self.host {
            bases.push(format!("http://{host}"));
        }
        for ip in &self.ips {
            let base = format!("http://{}", SocketAddr::new(*ip, port));
            if !bases.contains(&base) {
                bases.push(base);
            }
        }
        bases
    }

    /// The browser origins LAN binding contributes; the bases themselves.
    pub(crate) fn origins(&self, port: u16) -> Vec<String> {
        self.bases(port)
    }

    /// The host names a WebSocket may connect to, without ports: interface
    /// addresses first (bracketed when IPv6), then the pinned host.
    pub(crate) fn connect_hosts(&self) -> Vec<String> {
        let mut hosts: Vec<String> = self.ips.iter().map(|ip| url_host(*ip)).collect();
        if let Some(host) = &self.host {
            let name = host
                .rsplit_once(':')
                .map_or(host.as_str(), |(name, _)| name);
            hosts.push(name.to_owned());
        }
        hosts
    }
}

/// An IP in URL host form, bracketing IPv6.
pub(crate) fn url_host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    }
}

/// Normalizes a pinned LAN host to `host:port` form.
///
/// # Errors
///
/// Rejects a scheme, a path, whitespace, an empty host or a malformed port.
fn normalize_host(raw: &str, default_port: u16) -> Result<String, String> {
    let host = raw.trim();
    if host.is_empty() {
        return Err("--lan-host must not be empty".to_owned());
    }
    if host.contains("://") || host.contains('/') || host.chars().any(char::is_whitespace) {
        return Err("--lan-host must be a host or host:port without a scheme or path".to_owned());
    }
    if let Ok(address) = host.parse::<SocketAddr>() {
        return Ok(address.to_string());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, default_port).to_string());
    }
    if let Some(rest) = host.strip_prefix('[')
        && let Some((ip, tail)) = rest.split_once(']')
    {
        let ip: Ipv6Addr = ip
            .parse()
            .map_err(|_| "--lan-host has a malformed IPv6 address".to_owned())?;
        let port = if tail.is_empty() {
            default_port
        } else {
            tail.strip_prefix(':')
                .and_then(|port| port.parse().ok())
                .ok_or_else(|| "--lan-host has a malformed port".to_owned())?
        };
        return Ok(SocketAddr::new(IpAddr::V6(ip), port).to_string());
    }
    if let Some((name, port)) = host.rsplit_once(':') {
        if name.is_empty() || port.parse::<u16>().is_err() {
            return Err("--lan-host has a malformed host or port".to_owned());
        }
        return Ok(host.to_owned());
    }
    Ok(format!("{host}:{default_port}"))
}

/// Detected non-loopback interface addresses, ascending and deduplicated, with
/// the default-route address first.
fn lan_addresses() -> io::Result<Vec<IpAddr>> {
    let mut addresses: Vec<IpAddr> = if_addrs::get_if_addrs()?
        .into_iter()
        .map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(address) => IpAddr::V4(address.ip),
            if_addrs::IfAddr::V6(address) => IpAddr::V6(address.ip),
        })
        .filter(is_lan_ip)
        .collect();
    addresses.sort();
    addresses.dedup();
    prefer_address(&mut addresses, default_route_ip());
    Ok(addresses)
}

/// Moves `preferred` to the front, inserting it when the interface scan missed
/// it. Invite links and the startup banner use the first address.
fn prefer_address(addresses: &mut Vec<IpAddr>, preferred: Option<IpAddr>) {
    let Some(preferred) = preferred else {
        return;
    };
    if let Some(index) = addresses.iter().position(|ip| *ip == preferred) {
        addresses.remove(index);
    }
    addresses.insert(0, preferred);
}

/// The source address of the default IPv4 route, if the host has one.
///
/// Connecting a UDP socket only selects a route and sends no packet.
fn default_route_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    is_lan_ip(&ip).then_some(ip)
}

fn is_lan_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local(),
        IpAddr::V6(ip) => {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_unicast_link_local()
                && !ip.is_multicast()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips(raw: &[&str]) -> Vec<IpAddr> {
        raw.iter()
            .map(|raw| raw.parse().expect("an IP address"))
            .collect()
    }

    #[test]
    fn host_normalization_adds_the_default_port_and_keeps_explicit_ones() {
        assert_eq!(
            normalize_host("tt.local", 8787).expect("a hostname normalizes"),
            "tt.local:8787"
        );
        assert_eq!(
            normalize_host("tt.local:9000", 8787).expect("an explicit port is kept"),
            "tt.local:9000"
        );
        assert_eq!(
            normalize_host("192.168.1.5", 8787).expect("an IPv4 host normalizes"),
            "192.168.1.5:8787"
        );
        assert_eq!(
            normalize_host("[fd00::1]:9000", 8787).expect("a bracketed IPv6 normalizes"),
            "[fd00::1]:9000"
        );
        assert_eq!(
            normalize_host("[fd00::1]", 8787).expect("a bracketed IPv6 gets the port"),
            "[fd00::1]:8787"
        );
        assert!(normalize_host("http://tt.local", 8787).is_err());
        assert!(normalize_host("tt.local/path", 8787).is_err());
        assert!(normalize_host("tt.local:not-a-port", 8787).is_err());
        assert!(normalize_host("  ", 8787).is_err());
    }

    #[test]
    fn lan_filter_keeps_routable_addresses_and_skips_local_only_ones() {
        for address in [
            "192.168.1.5",
            "10.0.0.2",
            "172.16.0.2",
            "fd00::1",
            "2001:db8::1",
        ] {
            let ip: IpAddr = address.parse().expect("an IP address");
            assert!(is_lan_ip(&ip), "{address} should be a LAN address");
        }
        for address in [
            "127.0.0.1",
            "0.0.0.0",
            "169.254.1.1",
            "::1",
            "::",
            "fe80::1",
        ] {
            let ip: IpAddr = address.parse().expect("an IP address");
            assert!(!is_lan_ip(&ip), "{address} should be skipped");
        }
    }

    #[test]
    fn the_default_route_address_is_offered_first() {
        // Arrange
        let mut addresses = ips(&["10.0.0.2", "172.17.0.1", "192.168.1.5"]);
        let preferred: IpAddr = "192.168.1.5".parse().expect("an IP address");

        // Act
        prefer_address(&mut addresses, Some(preferred));

        // Assert
        assert_eq!(addresses, ips(&["192.168.1.5", "10.0.0.2", "172.17.0.1"]));
    }

    #[test]
    fn a_preferred_address_the_scan_missed_is_inserted_first() {
        // Arrange
        let mut addresses = ips(&["10.0.0.2", "192.168.1.5"]);
        let preferred: IpAddr = "172.17.0.1".parse().expect("an IP address");

        // Act
        prefer_address(&mut addresses, Some(preferred));

        // Assert
        assert_eq!(addresses, ips(&["172.17.0.1", "10.0.0.2", "192.168.1.5"]));
    }

    #[test]
    fn bases_keep_invite_order_and_drop_duplicates() {
        // Arrange
        let lan = LanAccess::new(
            Some("192.168.1.5:8787".to_owned()),
            ips(&["192.168.1.5", "172.17.0.1"]),
        );

        // Act
        let bases = lan.bases(8787);

        // Assert
        assert_eq!(bases, ["http://192.168.1.5:8787", "http://172.17.0.1:8787"]);
    }

    #[test]
    fn origins_cover_the_pinned_host_and_interface_addresses() {
        // Arrange
        let lan = LanAccess::new(
            Some("tt.local:8787".to_owned()),
            ips(&["192.168.1.5", "fd00::1"]),
        );

        // Act
        let origins = lan.origins(8787);

        // Assert
        assert_eq!(
            origins,
            vec![
                "http://tt.local:8787".to_owned(),
                "http://192.168.1.5:8787".to_owned(),
                "http://[fd00::1]:8787".to_owned(),
            ]
        );
    }

    #[test]
    fn connect_hosts_list_addresses_before_the_pinned_host_without_ports() {
        // Arrange
        let lan = LanAccess::new(
            Some("tt.local:8787".to_owned()),
            ips(&["192.168.1.5", "fd00::1"]),
        );

        // Act
        let hosts = lan.connect_hosts();

        // Assert
        assert_eq!(hosts, ["192.168.1.5", "[fd00::1]", "tt.local"]);
    }

    #[test]
    fn an_explicit_non_loopback_bind_is_advertised_without_a_scan() {
        let bind: SocketAddr = "192.168.1.5:9000".parse().expect("a socket address");
        assert_eq!(LanAccess::for_bind(bind).ips(), ips(&["192.168.1.5"]));

        let loopback: SocketAddr = "127.0.0.1:9000".parse().expect("a socket address");
        assert!(LanAccess::for_bind(loopback).is_empty());
        let any: SocketAddr = "0.0.0.0:9000".parse().expect("a socket address");
        assert!(LanAccess::for_bind(any).is_empty());
    }

    #[test]
    fn including_an_address_is_idempotent() {
        let mut lan = LanAccess::new(None, ips(&["10.0.0.2"]));
        lan.include("10.0.0.2".parse().expect("an IP address"));
        lan.include("10.0.0.3".parse().expect("an IP address"));
        assert_eq!(lan.ips(), ips(&["10.0.0.2", "10.0.0.3"]));
    }
}
