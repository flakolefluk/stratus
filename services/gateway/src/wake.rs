use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tracks the last request per host and decides when an environment is asleep.
///
/// The real gateway will combine this with the control-plane/operator state;
/// this type is the local, testable half of the wake decision.
#[derive(Debug)]
pub struct WakeRegistry {
    idle_after: Duration,
    last_request: Mutex<HashMap<String, Instant>>,
    active_connections: Mutex<HashMap<String, usize>>,
}

impl WakeRegistry {
    pub fn new(idle_after: Duration) -> Self {
        Self {
            idle_after,
            last_request: Mutex::new(HashMap::new()),
            active_connections: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_default_idle() -> Self {
        Self::new(Duration::from_secs(300))
    }

    /// Record a request and return whether this request woke the host.
    pub fn touch(&self, host: &str) -> bool {
        self.touch_with(host, self.idle_after)
    }

    pub fn touch_with(&self, host: &str, idle_after: Duration) -> bool {
        let mut registry = self.last_request.lock().expect("wake registry poisoned");
        let was_asleep = registry.get(host).is_none_or(|last| last.elapsed() > idle_after);
        registry.insert(host.to_string(), Instant::now());
        was_asleep
    }

    pub fn is_asleep(&self, host: &str) -> bool {
        let registry = self.last_request.lock().expect("wake registry poisoned");
        registry.get(host).is_none_or(|last| last.elapsed() > self.idle_after)
    }

    pub fn idle_for(&self, host: &str) -> Option<Duration> {
        let registry = self.last_request.lock().expect("wake registry poisoned");
        registry.get(host).map(Instant::elapsed)
    }

    pub fn forget(&self, host: &str) {
        let mut registry = self.last_request.lock().expect("wake registry poisoned");
        registry.remove(host);
    }

    /// An open WebSocket keeps the environment awake.
    pub fn begin_connection(&self, host: &str) {
        let mut connections = self.active_connections.lock().expect("connection registry poisoned");
        *connections.entry(host.to_string()).or_insert(0) += 1;
    }

    pub fn end_connection(&self, host: &str) {
        let mut connections = self.active_connections.lock().expect("connection registry poisoned");

        if let Some(count) = connections.get_mut(host) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                connections.remove(host);
            }
        }
    }

    pub fn has_active_connections(&self, host: &str) -> bool {
        self.active_connections
            .lock()
            .expect("connection registry poisoned")
            .contains_key(host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_request_wakes_an_unknown_host() {
        let registry = WakeRegistry::with_default_idle();
        assert!(registry.touch("app.example.com"));
        assert!(!registry.is_asleep("app.example.com"));
    }

    #[test]
    fn second_request_does_not_wake() {
        let registry = WakeRegistry::with_default_idle();
        assert!(registry.touch("app.example.com"));
        assert!(!registry.touch("app.example.com"));
    }

    #[test]
    fn zero_idle_marks_the_host_asleep_immediately() {
        let registry = WakeRegistry::new(Duration::ZERO);
        assert!(registry.touch("app.example.com"));
        assert!(registry.touch("app.example.com"));
    }

    #[test]
    fn forgetting_resets_the_host() {
        let registry = WakeRegistry::with_default_idle();
        registry.touch("app.example.com");
        registry.forget("app.example.com");
        assert!(registry.is_asleep("app.example.com"));
        assert!(registry.touch("app.example.com"));
    }

    #[test]
    fn hosts_are_isolated() {
        let registry = WakeRegistry::with_default_idle();
        assert!(registry.touch("a.example.com"));
        assert!(registry.touch("b.example.com"));
        assert!(!registry.touch("a.example.com"));
    }

    #[test]
    fn active_connections_keep_a_host_awake() {
        let registry = WakeRegistry::with_default_idle();
        registry.begin_connection("app.example.com");
        assert!(registry.has_active_connections("app.example.com"));

        registry.begin_connection("app.example.com");
        registry.end_connection("app.example.com");
        assert!(registry.has_active_connections("app.example.com"));

        registry.end_connection("app.example.com");
        assert!(!registry.has_active_connections("app.example.com"));
    }
}
