//! Bounded in-memory cache for public, cacheable GET responses.
//!
//! The gateway only stores what upstream explicitly marks public, never touches
//! requests carrying credentials or cookies, and evicts in insertion order when
//! the byte budget or entry cap is exceeded.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use http::HeaderMap;

/// A stored response ready to be replayed.
pub struct CachedResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

struct Entry {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    stored: Instant,
    ttl: Duration,
    bytes: usize,
    /// Values from `Cache-Tag`/`Cache-Tags`, used for tag purges.
    tags: Vec<String>,
}

struct Inner {
    entries: HashMap<String, Entry>,
    order: VecDeque<String>,
    bytes: usize,
}

pub struct ResponseCache {
    inner: Mutex<Inner>,
    capacity: usize,
    max_entries: usize,
    max_ttl: Duration,
}

impl ResponseCache {
    /// `capacity` is the byte budget; `0` disables the cache entirely.
    pub fn new(capacity: usize, max_ttl: Duration) -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
                order: VecDeque::new(),
                bytes: 0,
            }),
            capacity,
            max_entries: 4096,
            max_ttl,
        }
    }

    pub fn enabled(&self) -> bool {
        self.capacity > 0
    }

    pub fn get(&self, key: &str, now: Instant) -> Option<CachedResponse> {
        let mut inner = self.inner.lock().expect("cache lock poisoned");
        let expired = inner
            .entries
            .get(key)
            .is_some_and(|entry| now.duration_since(entry.stored) >= entry.ttl);

        if expired {
            if let Some(entry) = inner.entries.remove(key) {
                inner.bytes = inner.bytes.saturating_sub(entry.bytes);
            }
            inner.order.retain(|candidate| candidate != key);
            return None;
        }

        inner.entries.get(key).map(|entry| CachedResponse {
            status: entry.status,
            headers: entry.headers.clone(),
            body: entry.body.clone(),
        })
    }

    pub fn insert(
        &self,
        key: &str,
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        ttl: Duration,
        now: Instant,
    ) {
        if !self.enabled() || ttl.is_zero() {
            return;
        }

        let ttl = ttl.min(self.max_ttl);
        let bytes = body.len() + key.len() + 64;
        if bytes > self.capacity / 2 {
            return;
        }

        let tags = cache_tags(&headers);

        let mut inner = self.inner.lock().expect("cache lock poisoned");

        if let Some(previous) = inner.entries.remove(key) {
            inner.bytes = inner.bytes.saturating_sub(previous.bytes);
            inner.order.retain(|candidate| candidate != key);
        }

        while inner.bytes + bytes > self.capacity || inner.entries.len() >= self.max_entries {
            let Some(oldest) = inner.order.pop_front() else {
                break;
            };
            if let Some(entry) = inner.entries.remove(&oldest) {
                inner.bytes = inner.bytes.saturating_sub(entry.bytes);
            }
        }

        inner.bytes += bytes;
        inner.order.push_back(key.to_string());
        inner.entries.insert(
            key.to_string(),
            Entry {
                status,
                headers,
                body,
                stored: now,
                ttl,
                bytes,
                tags,
            },
        );
    }

    /// Drop every stored response for `host`, returning how many were removed.
    ///
    /// Cache keys start with `METHOD host/path`, so the host is matched up to
    /// its trailing slash; `a.example.com` never matches `a.example.com.evil`.
    pub fn purge_host(&self, host: &str) -> usize {
        let prefix = format!("{host}/");
        let mut inner = self.inner.lock().expect("cache lock poisoned");
        let keys = inner
            .entries
            .keys()
            .filter(|key| key.split_once(' ').is_some_and(|(_, rest)| rest.starts_with(&prefix)))
            .cloned()
            .collect::<Vec<_>>();

        drop_keys(&mut inner, &keys);
        keys.len()
    }

    /// Drop this host's responses carrying `tag`, returning how many were
    /// removed. Tags are scoped to the host so two environments that both tag
    /// `sitemap` never purge each other.
    pub fn purge_tag(&self, host: &str, tag: &str) -> usize {
        let prefix = format!("{host}/");
        let mut inner = self.inner.lock().expect("cache lock poisoned");
        let keys = inner
            .entries
            .iter()
            .filter(|(key, _)| key.split_once(' ').is_some_and(|(_, rest)| rest.starts_with(&prefix)))
            .filter(|(_, entry)| entry.tags.iter().any(|stored| stored == tag))
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();

        drop_keys(&mut inner, &keys);
        keys.len()
    }

    /// Drop one URL for `host`, including its canary variant.
    ///
    /// `purged` counts stored entries, so a URL that was never cached removes
    /// nothing instead of reporting the variants it looked for.
    pub fn purge_path(&self, host: &str, path_and_query: &str) -> usize {
        let key = format!("GET {host}{path_and_query}");
        let canary = format!("{key} canary");
        let keys = [key.clone(), canary].to_vec();

        let mut inner = self.inner.lock().expect("cache lock poisoned");
        let removed = keys
            .iter()
            .filter(|candidate| inner.entries.contains_key(*candidate))
            .count();
        drop_keys(&mut inner, &keys);

        removed
    }

    pub fn len(&self) -> usize {
        self.inner.lock().expect("cache lock poisoned").entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Most tags a single response may carry; anything beyond is ignored.
const MAX_TAGS: usize = 32;
/// Longest tag the gateway indexes.
const MAX_TAG_LEN: usize = 64;

fn drop_keys(inner: &mut Inner, keys: &[String]) {
    for key in keys {
        if let Some(entry) = inner.entries.remove(key) {
            inner.bytes = inner.bytes.saturating_sub(entry.bytes);
        }
        inner.order.retain(|candidate| candidate != key);
    }
}

/// Values from `Cache-Tag`/`Cache-Tags` response headers.
///
/// Apps tag responses so a deploy can purge related pages without flushing the
/// host. Values are comma or whitespace separated; empty and oversized tags are
/// dropped, duplicates collapse.
pub fn cache_tags(headers: &[(String, String)]) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();

    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("cache-tag") && !name.eq_ignore_ascii_case("cache-tags") {
            continue;
        }

        for tag in value.split([',', ' ', '\t']) {
            let tag = tag.trim();
            if tag.is_empty() || tag.len() > MAX_TAG_LEN {
                continue;
            }
            if tags.iter().any(|stored| stored == tag) {
                continue;
            }
            if tags.len() >= MAX_TAGS {
                return tags;
            }
            tags.push(tag.to_string());
        }
    }

    tags
}

/// Only anonymous `GET` requests are candidates; credentials and cookies are
/// per-user state and must never be replayed to someone else.
pub fn cacheable_request(method: &str, headers: &HeaderMap) -> bool {
    method == "GET" && !headers.contains_key(http::header::AUTHORIZATION) && !headers.contains_key(http::header::COOKIE)
}

/// Reads `Cache-Control` and returns the freshness lifetime the gateway may
/// apply. Anything explicitly private or unsafe is refused.
pub fn cache_ttl(headers: &HeaderMap, max_ttl: Duration) -> Option<Duration> {
    if headers.contains_key(http::header::SET_COOKIE) {
        return None;
    }

    let directive = headers
        .get(http::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())?;

    let mut public = false;
    let mut lifetime = None;

    for part in directive.split(',') {
        let part = part.trim();
        let (name, value) = match part.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim().trim_matches('"'))),
            None => (part, None),
        };

        match name.to_ascii_lowercase().as_str() {
            "public" => public = true,
            "private" | "no-store" | "no-cache" => return None,
            "s-maxage" | "max-age" => {
                if let Some(seconds) = value.and_then(|value| value.parse::<u64>().ok()) {
                    lifetime = Some(Duration::from_secs(seconds));
                }
            }
            _ => {}
        }
    }

    let lifetime = lifetime?;
    if !public || lifetime.is_zero() {
        return None;
    }

    Some(lifetime.min(max_ttl))
}

/// Fingerprinted asset suffixes a self-hosted gateway can cache even when the
/// app omits `Cache-Control` (Laravel's Vite build does exactly that).
const STATIC_SUFFIXES: &[&str] = &[
    ".css", ".js", ".mjs", ".map", ".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp", ".avif", ".ico", ".woff",
    ".woff2", ".ttf", ".otf", ".eot", ".mp4", ".webm",
];

/// True when the path looks like a static asset. Query strings are ignored.
pub fn is_static_path(path_and_query: &str) -> bool {
    let path = path_and_query.split('?').next().unwrap_or(path_and_query);
    let path = path.to_ascii_lowercase();

    STATIC_SUFFIXES.iter().any(|suffix| path.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn only_anonymous_get_requests_are_cacheable() {
        let empty = HeaderMap::new();
        assert!(cacheable_request("GET", &empty));
        assert!(!cacheable_request("POST", &empty));
        assert!(!cacheable_request(
            "GET",
            &headers(&[("authorization", "Bearer secret")])
        ));
        assert!(!cacheable_request("GET", &headers(&[("cookie", "a=b")])));
    }

    #[test]
    fn reads_public_max_age() {
        let max = Duration::from_secs(300);
        assert_eq!(
            cache_ttl(&headers(&[("cache-control", "public, max-age=60")]), max),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            cache_ttl(&headers(&[("cache-control", "public, s-maxage=120")]), max),
            Some(Duration::from_secs(120))
        );
        assert_eq!(
            cache_ttl(&headers(&[("cache-control", "public, max-age=9999")]), max),
            Some(max)
        );
    }

    #[test]
    fn refuses_private_and_uncacheable_responses() {
        let max = Duration::from_secs(300);
        for directive in [
            "private, max-age=60",
            "public, no-store",
            "public, no-cache",
            "max-age=60",
            "public",
        ] {
            assert_eq!(
                cache_ttl(&headers(&[("cache-control", directive)]), max),
                None,
                "{directive}"
            );
        }
        assert_eq!(
            cache_ttl(
                &headers(&[("cache-control", "public, max-age=60"), ("set-cookie", "session=1")]),
                max
            ),
            None
        );
    }

    #[test]
    fn recognizes_static_asset_paths() {
        assert!(is_static_path("/build/assets/app-BmSfDilM.js"));
        assert!(is_static_path("/favicon.ico?v=2"));
        assert!(is_static_path("/fonts/inter.woff2"));
        assert!(!is_static_path("/siren"));
        assert!(!is_static_path("/api/applications"));
        assert!(!is_static_path("/data.json"));
    }

    #[test]
    fn stores_and_replays_a_response() {
        let cache = ResponseCache::new(4096, Duration::from_secs(300));
        let now = Instant::now();
        let key = "GET example.test/style.css";

        cache.insert(
            key,
            200,
            vec![("content-type".into(), "text/css".into())],
            b"body".to_vec(),
            Duration::from_secs(60),
            now,
        );

        let hit = cache.get(key, now).expect("cache hit");
        assert_eq!(hit.status, 200);
        assert_eq!(hit.body, b"body");
        assert_eq!(hit.headers[0].0, "content-type");
    }

    #[test]
    fn expires_entries() {
        let cache = ResponseCache::new(4096, Duration::from_secs(300));
        let now = Instant::now();

        cache.insert("k", 200, Vec::new(), b"body".to_vec(), Duration::from_secs(1), now);

        assert!(cache.get("k", now).is_some());
        assert!(cache.get("k", now + Duration::from_secs(2)).is_none());
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn evicts_oldest_entries_over_budget() {
        let cache = ResponseCache::new(1200, Duration::from_secs(300));
        let now = Instant::now();

        for index in 0..10 {
            cache.insert(
                &format!("key-{index}"),
                200,
                Vec::new(),
                vec![b'x'; 300],
                Duration::from_secs(60),
                now,
            );
        }

        assert!(cache.get("key-0", now).is_none());
        assert!(cache.get("key-9", now).is_some());
    }

    #[test]
    fn refuses_oversized_and_zero_ttl_entries() {
        let cache = ResponseCache::new(1000, Duration::from_secs(300));
        let now = Instant::now();

        cache.insert("big", 200, Vec::new(), vec![b'x'; 2000], Duration::from_secs(60), now);
        assert!(cache.get("big", now).is_none());

        cache.insert("ttl", 200, Vec::new(), b"small".to_vec(), Duration::ZERO, now);
        assert!(cache.get("ttl", now).is_none());
    }

    #[test]
    fn purges_only_the_given_host() {
        let cache = ResponseCache::new(4096, Duration::from_secs(300));
        let now = Instant::now();
        let insert = |host: &str, path: &str| {
            cache.insert(
                &format!("GET {host}{path}"),
                200,
                Vec::new(),
                b"body".to_vec(),
                Duration::from_secs(60),
                now,
            );
        };
        insert("a.example.com", "/one");
        insert("a.example.com", "/two");
        insert("b.example.com", "/one");

        assert_eq!(cache.purge_host("a.example.com"), 2);
        assert_eq!(cache.len(), 1);
        assert!(cache.get("GET b.example.com/one", now).is_some());
        assert_eq!(cache.purge_host("a.example.com.evil"), 0);
    }

    #[test]
    fn reads_cache_tags_from_both_headers() {
        let tags = cache_tags(&[
            ("Cache-Tag".into(), "page, sitemap".into()),
            ("cache-tags".into(), "sitemap  blog\t".into()),
            ("cache-control".into(), "public, max-age=60".into()),
            ("Cache-Tag".into(), ", ,".into()),
        ]);
        assert_eq!(tags, vec!["page", "sitemap", "blog"]);

        let oversized = "x".repeat(65);
        assert!(cache_tags(&[("cache-tag".into(), oversized)]).is_empty());
    }

    #[test]
    fn purges_a_tag_only_for_the_given_host() {
        let cache = ResponseCache::new(8192, Duration::from_secs(300));
        let now = Instant::now();
        let insert = |host: &str, path: &str, tags: &[(&str, &str)]| {
            let headers = tags
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect::<Vec<_>>();
            cache.insert(
                &format!("GET {host}{path}"),
                200,
                headers,
                b"body".to_vec(),
                Duration::from_secs(60),
                now,
            );
        };
        insert("a.example.com", "/one", &[("cache-tag", "sitemap")]);
        insert("a.example.com", "/two", &[("cache-tag", "blog")]);
        insert("a.example.com", "/three", &[]);
        insert("b.example.com", "/one", &[("cache-tag", "sitemap")]);

        assert_eq!(cache.purge_tag("a.example.com", "sitemap"), 1);
        assert!(cache.get("GET a.example.com/one", now).is_none());
        assert!(cache.get("GET a.example.com/two", now).is_some());
        assert!(cache.get("GET a.example.com/three", now).is_some());
        assert!(cache.get("GET b.example.com/one", now).is_some());

        assert_eq!(cache.purge_tag("a.example.com", "sitemap"), 0);
        assert_eq!(cache.purge_tag("a.example.com.evil", "blog"), 0);
    }

    #[test]
    fn purges_one_url_and_its_canary_variant() {
        let cache = ResponseCache::new(8192, Duration::from_secs(300));
        let now = Instant::now();
        let insert = |key: &str| {
            cache.insert(key, 200, Vec::new(), b"body".to_vec(), Duration::from_secs(60), now);
        };
        insert("GET a.example.com/page?x=1");
        insert("GET a.example.com/page?x=1 canary");
        insert("GET a.example.com/page?x=2");
        insert("GET b.example.com/page?x=1");

        assert_eq!(cache.purge_path("a.example.com", "/page?x=1"), 2);
        assert!(cache.get("GET a.example.com/page?x=1", now).is_none());
        assert!(cache.get("GET a.example.com/page?x=1 canary", now).is_none());
        assert!(cache.get("GET a.example.com/page?x=2", now).is_some());
        assert!(cache.get("GET b.example.com/page?x=1", now).is_some());

        assert_eq!(cache.purge_path("a.example.com", "/page?x=1"), 0);
    }
}
