use std::collections::BTreeMap;

/// Where a variable came from. Later sources override earlier ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EnvSource {
    Injected,
    Secret,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVar {
    pub key: String,
    pub value: String,
    pub source: EnvSource,
}

impl EnvVar {
    pub fn injected(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            source: EnvSource::Injected,
        }
    }

    pub fn secret(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            source: EnvSource::Secret,
        }
    }

    pub fn custom(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            source: EnvSource::Custom,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResolvedEnv {
    values: BTreeMap<String, String>,
    sources: BTreeMap<String, EnvSource>,
}

impl ResolvedEnv {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn source(&self, key: &str) -> Option<EnvSource> {
        self.sources.get(key).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.values.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Resolve a `${NAME}` / `$NAME` reference. Secrets are never referenceable,
    /// and unknown names resolve to an empty string.
    fn reference(&self, name: &str) -> &str {
        match self.sources.get(name) {
            Some(EnvSource::Secret) => "",
            Some(_) => self.values.get(name).map(String::as_str).unwrap_or(""),
            None => "",
        }
    }
}

/// Merge variables with Laravel Cloud precedence:
/// custom > linked secret > injected resource variable.
///
/// References only see variables resolved before them, plus injected vars
/// (which come first). This mirrors "a variable defined above it".
pub fn resolve(vars: &[EnvVar]) -> ResolvedEnv {
    let mut ordered: Vec<&EnvVar> = Vec::with_capacity(vars.len());

    for source in [EnvSource::Injected, EnvSource::Secret, EnvSource::Custom] {
        for var in vars.iter().filter(|v| v.source == source) {
            if let Some(position) = ordered.iter().position(|v| v.key == var.key) {
                ordered.remove(position);
            }
            ordered.push(var);
        }
    }

    let mut resolved = ResolvedEnv::default();

    for var in ordered {
        let value = expand(&var.value, &resolved);
        resolved.sources.insert(var.key.clone(), var.source);
        resolved.values.insert(var.key.clone(), value);
    }

    resolved
}

fn expand(input: &str, resolved: &ResolvedEnv) -> String {
    let mut output = String::with_capacity(input.len());
    let mut index = 0;

    while index < input.len() {
        let rest = &input[index..];
        let character = rest.chars().next().expect("index is in bounds");
        let width = character.len_utf8();

        if character != '$' {
            output.push(character);
            index += width;
            continue;
        }

        let after_dollar = index + 1;

        if input[after_dollar..].starts_with('{') {
            if let Some(close) = input[after_dollar + 1..].find('}') {
                let name_start = after_dollar + 1;
                let name_end = name_start + close;
                let name = &input[name_start..name_end];

                if is_valid_name(name) {
                    output.push_str(resolved.reference(name));
                    index = name_end + 1;
                    continue;
                }
            }

            output.push('$');
            index += 1;
            continue;
        }

        if input[after_dollar..]
            .chars()
            .next()
            .is_some_and(|next| next.is_ascii_uppercase())
        {
            let mut end = after_dollar;
            for (offset, next) in input[after_dollar..].char_indices() {
                if next.is_ascii_uppercase() || next.is_ascii_digit() || next == '_' {
                    end = after_dollar + offset + next.len_utf8();
                } else {
                    break;
                }
            }

            let name = &input[after_dollar..end];
            output.push_str(resolved.reference(name));
            index = end;
            continue;
        }

        output.push('$');
        index += 1;
    }

    output
}

fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_overrides_secret_and_injected() {
        let resolved = resolve(&[
            EnvVar::injected("DB_HOST", "db.internal"),
            EnvVar::secret("DB_HOST", "secret-host"),
            EnvVar::custom("DB_HOST", "custom-host"),
        ]);

        assert_eq!(resolved.get("DB_HOST"), Some("custom-host"));
        assert_eq!(resolved.source("DB_HOST"), Some(EnvSource::Custom));
    }

    #[test]
    fn references_resolve_to_earlier_custom_values() {
        let resolved = resolve(&[
            EnvVar::custom("API_HOST", "api.example.com"),
            EnvVar::custom("API_BASE_URL", "https://${API_HOST}/v1"),
            EnvVar::custom("CALLBACK_URL", "$APP_URL/auth/callback"),
            EnvVar::injected("APP_URL", "https://app.example.com"),
        ]);

        assert_eq!(resolved.get("API_BASE_URL"), Some("https://api.example.com/v1"));
        assert_eq!(
            resolved.get("CALLBACK_URL"),
            Some("https://app.example.com/auth/callback")
        );
    }

    #[test]
    fn references_to_later_variables_resolve_empty() {
        let resolved = resolve(&[EnvVar::custom("A", "${B}"), EnvVar::custom("B", "later")]);

        assert_eq!(resolved.get("A"), Some(""));
        assert_eq!(resolved.get("B"), Some("later"));
    }

    #[test]
    fn secrets_are_not_referenceable() {
        let resolved = resolve(&[
            EnvVar::secret("STRIPE_SECRET", "sk_live"),
            EnvVar::custom("PAYMENT_URL", "https://api.stripe.com/${STRIPE_SECRET}"),
        ]);

        assert_eq!(resolved.get("PAYMENT_URL"), Some("https://api.stripe.com/"));
    }

    #[test]
    fn lowercase_dollar_is_literal() {
        let resolved = resolve(&[EnvVar::custom("PASSWORD", "pa$sw0rd")]);
        assert_eq!(resolved.get("PASSWORD"), Some("pa$sw0rd"));
    }

    #[test]
    fn uppercase_dollar_without_braces_is_a_reference() {
        let resolved = resolve(&[EnvVar::custom("PASSWORD", "pa$Sw0rd")]);
        assert_eq!(resolved.get("PASSWORD"), Some("paw0rd"));
    }

    #[test]
    fn unknown_and_malformed_references_become_empty_or_literal() {
        let resolved = resolve(&[
            EnvVar::custom("A", "${UNKNOWN}"),
            EnvVar::custom("B", "${lowercase}"),
            EnvVar::custom("C", "${}"),
        ]);

        assert_eq!(resolved.get("A"), Some(""));
        assert_eq!(resolved.get("B"), Some("${lowercase}"));
        assert_eq!(resolved.get("C"), Some("${}"));
    }
}
