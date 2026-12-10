use std::collections::HashMap;

/// Where a host routes, plus the environment metadata needed for wake.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteTarget {
    pub upstream: String,
    /// Optional candidate Service served to `x-stratus-canary` requests.
    pub canary_upstream: Option<String>,
    /// Percentage of ordinary requests sent to the canary.
    pub canary_weight: u8,
    /// When set, answer every request with a 503 maintenance page.
    pub maintenance_message: Option<String>,
    /// Answer every request with a 503 paused page.
    pub paused: bool,
    pub environment: String,
    pub namespace: String,
    pub scale_to_zero: bool,
    pub sleep_seconds: u64,
    /// Fan out Pusher event publishes to every endpoint of the service.
    pub fan_out: bool,
    /// Pin WebSocket connections to one endpoint so stateful channels
    /// (presence) share a single node.
    pub sticky_ws: bool,
    /// Secret name holding `username`/`password` for HTTP Basic auth.
    pub basic_auth_secret: Option<String>,
    /// Send HSTS/nosniff/frame/referrer headers; defaults to on.
    pub security_headers: Option<bool>,
    /// CIDRs allowed to reach the environment; empty allows everyone.
    pub allowed_cidrs: Vec<String>,
    /// Per-environment token bucket (requests/second, burst).
    pub rate_limit: Option<(f64, f64)>,
    /// Redirect plain HTTP to HTTPS for this environment.
    pub force_https: bool,
    /// Path prefixes blocked at the edge (403).
    pub blocked_paths: Vec<String>,
    /// Maximum request body in bytes (413 above it).
    pub max_body_bytes: Option<u64>,
}

impl RouteTarget {
    pub fn static_upstream(upstream: impl Into<String>) -> Self {
        Self {
            upstream: upstream.into(),
            ..Default::default()
        }
    }

    /// Whether the path is blocked by one of the configured prefixes.
    pub fn blocks_path(&self, path: &str) -> bool {
        self.blocked_paths
            .iter()
            .any(|prefix| !prefix.is_empty() && path.starts_with(prefix.as_str()))
    }

    pub fn is_managed(&self) -> bool {
        !self.environment.is_empty() && !self.namespace.is_empty()
    }

    pub fn sends_security_headers(&self) -> bool {
        self.security_headers.unwrap_or(true)
    }

    pub fn allows_ip(&self, ip: std::net::IpAddr) -> bool {
        self.allowed_cidrs.is_empty() || self.allowed_cidrs.iter().any(|cidr| ip_matches_cidr(ip, cidr))
    }
}

/// Match an IPv4/IPv6 address against a CIDR (or bare address).
pub fn ip_matches_cidr(ip: std::net::IpAddr, cidr: &str) -> bool {
    use std::net::IpAddr;

    let (address, bits) = match cidr.split_once('/') {
        Some((address, bits)) => match (address.trim().parse::<IpAddr>(), bits.trim().parse::<u8>()) {
            (Ok(address), Ok(bits)) => (address, bits),
            _ => return false,
        },
        None => match cidr.trim().parse::<IpAddr>() {
            Ok(address) => (address, if address.is_ipv4() { 32 } else { 128 }),
            Err(_) => return false,
        },
    };

    match (ip, address) {
        (IpAddr::V4(ip), IpAddr::V4(network)) if bits <= 32 => {
            let mask = if bits == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(bits))
            };
            (u32::from(ip) & mask) == (u32::from(network) & mask)
        }
        (IpAddr::V6(ip), IpAddr::V6(network)) if bits <= 128 => {
            let mask = if bits == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(bits))
            };
            (u128::from(ip) & mask) == (u128::from(network) & mask)
        }
        _ => false,
    }
}

/// Host → target table.
///
/// `GATEWAY_ROUTES` format:
///   `siren.local=http://127.0.0.1:18082,api.local=http://10.0.0.12:8080`
///
/// A `*` entry is the fallback upstream. Environment CRs add managed targets.
#[derive(Debug, Clone, Default)]
pub struct Routes {
    exact: HashMap<String, RouteTarget>,
    wildcards: Vec<(String, RouteTarget)>,
    fallback: Option<RouteTarget>,
}

impl Routes {
    pub fn parse(input: &str) -> Self {
        let mut routes = Self::default();

        for entry in input.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
            let Some((host, upstream)) = entry.split_once('=') else {
                continue;
            };

            let host = host.trim().to_ascii_lowercase();
            let upstream = upstream.trim().trim_end_matches('/').to_string();

            if upstream.is_empty() {
                continue;
            }

            let target = RouteTarget::static_upstream(upstream);

            if host == "*" {
                routes.fallback = Some(target);
            } else if let Some(suffix) = host.strip_prefix('*') {
                routes.wildcards.push((suffix.to_string(), target));
            } else {
                routes.exact.insert(host, target);
            }
        }

        routes
    }

    pub fn insert(&mut self, host: impl Into<String>, target: RouteTarget) {
        self.exact.insert(host.into().trim().to_ascii_lowercase(), target);
    }

    pub fn resolve(&self, host: &str) -> Option<&RouteTarget> {
        let host = host.split(':').next().unwrap_or(host).trim().to_ascii_lowercase();

        self.exact
            .get(&host)
            .or_else(|| {
                self.wildcards
                    .iter()
                    .find(|(suffix, _)| host.ends_with(suffix))
                    .map(|(_, target)| target)
            })
            .or(self.fallback.as_ref())
    }

    /// Whether an exact or wildcard route names this host, ignoring the
    /// catch-all fallback.
    pub fn matches(&self, host: &str) -> bool {
        let host = host.split(':').next().unwrap_or(host).trim().to_ascii_lowercase();

        self.exact.contains_key(&host) || self.wildcards.iter().any(|(suffix, _)| host.ends_with(suffix))
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.wildcards.is_empty() && self.fallback.is_none()
    }

    pub fn len(&self) -> usize {
        self.exact.len() + self.wildcards.len() + usize::from(self.fallback.is_some())
    }

    pub fn managed_targets(&self) -> Vec<(String, RouteTarget)> {
        self.exact
            .iter()
            .filter(|(_, target)| target.is_managed())
            .map(|(host, target)| (host.clone(), target.clone()))
            .collect()
    }

    /// Overlay another table on top of this one. Dynamic CR routes win over
    /// static `GATEWAY_ROUTES`, while unrelated static hosts are kept.
    pub fn merge(&mut self, other: Routes) {
        self.exact.extend(other.exact);
        self.wildcards.extend(other.wildcards);
        if other.fallback.is_some() {
            self.fallback = other.fallback;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RouteTarget;
    use super::*;

    #[test]
    fn parses_exact_and_fallback_routes() {
        let routes = Routes::parse("siren.local=http://127.0.0.1:18082, *.example.com=http://10.0.0.2:8080");

        assert_eq!(
            routes.resolve("siren.local").map(|target| target.upstream.as_str()),
            Some("http://127.0.0.1:18082")
        );
        assert_eq!(
            routes
                .resolve("anything.example.com")
                .map(|target| target.upstream.as_str()),
            Some("http://10.0.0.2:8080")
        );
        assert_eq!(routes.resolve("unknown.local"), None);
    }

    #[test]
    fn host_header_ports_are_ignored() {
        let routes = Routes::parse("siren.local=http://127.0.0.1:18082");

        assert_eq!(
            routes
                .resolve("siren.local:18083")
                .map(|target| target.upstream.as_str()),
            Some("http://127.0.0.1:18082")
        );
        assert_eq!(
            routes.resolve("SIREN.LOCAL").map(|target| target.upstream.as_str()),
            Some("http://127.0.0.1:18082")
        );
    }

    #[test]
    fn matches_ignores_ports_case_and_fallback() {
        let routes = Routes::parse(
            "siren.local=http://127.0.0.1:18082, *.example.com=http://10.0.0.2:8080, *=http://127.0.0.1:9999",
        );

        assert!(routes.matches("SIREN.local:18084"));
        assert!(routes.matches("anything.example.com"));
        assert!(!routes.matches("example.com"));
        assert!(!routes.matches("unknown.local"));
    }

    #[test]
    fn invalid_entries_are_skipped() {
        let routes = Routes::parse("nope, =http://x, siren.local=, good.local=http://ok/");

        assert_eq!(
            routes.resolve("good.local").map(|target| target.upstream.as_str()),
            Some("http://ok")
        );
        assert_eq!(routes.resolve("siren.local"), None);
        assert_eq!(routes.resolve("nope"), None);
    }

    #[test]
    fn matches_ipv4_and_ipv6_cidrs() {
        use std::net::IpAddr;

        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        assert!(ip_matches_cidr(ip, "203.0.113.0/24"));
        assert!(!ip_matches_cidr(ip, "198.51.100.0/24"));
        assert!(ip_matches_cidr(ip, "203.0.113.7"));
        assert!(!ip_matches_cidr(ip, "not-a-cidr"));

        let ip: IpAddr = "2001:db8::1".parse().unwrap();
        assert!(ip_matches_cidr(ip, "2001:db8::/32"));
    }

    #[test]
    fn managed_targets_carry_environment_metadata() {
        let mut routes = Routes::default();
        routes.insert(
            "siren.local",
            RouteTarget {
                upstream: "http://production.default.svc.cluster.local:80".to_string(),
                canary_upstream: None,
                canary_weight: 0,
                maintenance_message: None,
                paused: false,
                environment: "production".to_string(),
                namespace: "default".to_string(),
                scale_to_zero: true,
                sleep_seconds: 30,
                fan_out: false,
                sticky_ws: false,
                basic_auth_secret: None,
                security_headers: None,
                allowed_cidrs: Vec::new(),
                rate_limit: None,
                force_https: false,
                blocked_paths: Vec::new(),
                max_body_bytes: None,
            },
        );

        let target = routes.resolve("siren.local").expect("route");
        assert!(target.is_managed());
        assert!(target.scale_to_zero);
        assert_eq!(target.sleep_seconds, 30);
    }

    #[test]
    fn blocked_paths_match_prefixes() {
        let mut target = RouteTarget::static_upstream("http://upstream");
        target.blocked_paths = vec!["/admin".to_string(), "/.env".to_string()];

        assert!(target.blocks_path("/admin"));
        assert!(target.blocks_path("/admin/users"));
        assert!(target.blocks_path("/.env"));
        assert!(!target.blocks_path("/about"));
        assert!(target.blocks_path("/administrator"));
    }
}
