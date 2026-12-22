//! Supported application runtimes.
//!
//! The runtime identifier is stored on the application and selects the build
//! spec, the doctor rule set, and the default commands. Unknown values are
//! rejected instead of silently falling back to another runtime.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeKind {
    LaravelRust,
    LaravelPhp,
    LaravelGo,
}

impl RuntimeKind {
    pub const ALL: [Self; 3] = [Self::LaravelRust, Self::LaravelPhp, Self::LaravelGo];

    /// The runtime assigned to new applications.
    pub const DEFAULT: Self = Self::LaravelRust;

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LaravelRust => "laravel-rust",
            Self::LaravelPhp => "php-laravel",
            Self::LaravelGo => "laravel-go",
        }
    }

    /// Parse a runtime identifier. Surrounding whitespace is ignored.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "laravel-rust" => Some(Self::LaravelRust),
            "php-laravel" => Some(Self::LaravelPhp),
            "laravel-go" => Some(Self::LaravelGo),
            _ => None,
        }
    }

    pub fn is_supported(value: &str) -> bool {
        Self::parse(value).is_some()
    }

    /// Human-readable error listing the accepted identifiers.
    pub fn unsupported_message(value: &str) -> String {
        let supported = Self::ALL
            .iter()
            .map(|runtime| runtime.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("unsupported runtime `{value}`; supported runtimes: {supported}")
    }
}

#[cfg(test)]
mod tests {
    use super::RuntimeKind;

    #[test]
    fn parses_known_runtimes_and_rejects_unknown() {
        assert_eq!(RuntimeKind::parse("laravel-rust"), Some(RuntimeKind::LaravelRust));
        assert_eq!(RuntimeKind::parse(" php-laravel "), Some(RuntimeKind::LaravelPhp));
        assert_eq!(RuntimeKind::parse("laravel-go"), Some(RuntimeKind::LaravelGo));
        assert_eq!(RuntimeKind::parse(" laravel-go "), Some(RuntimeKind::LaravelGo));
        assert_eq!(RuntimeKind::parse("php"), None);
        assert_eq!(RuntimeKind::parse("go"), None);
        assert_eq!(RuntimeKind::parse("node"), None);
        assert_eq!(RuntimeKind::parse(""), None);
        assert_eq!(RuntimeKind::DEFAULT.as_str(), "laravel-rust");
        assert!(RuntimeKind::is_supported("php-laravel"));
        assert!(RuntimeKind::is_supported("laravel-go"));
        assert!(!RuntimeKind::is_supported("next"));
    }

    #[test]
    fn unsupported_message_names_every_supported_runtime() {
        let message = RuntimeKind::unsupported_message("node");
        assert!(message.contains("node"));
        assert!(message.contains("laravel-rust"));
        assert!(message.contains("php-laravel"));
        assert!(message.contains("laravel-go"));
    }
}
