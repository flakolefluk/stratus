//! Pull-request preview naming shared by the control plane and operator.
//!
//! A preview is an `Environment` derived from a base environment. Both sides
//! must agree on the object name and hostname, so the rules live here.

/// Maximum length of a Kubernetes object name before Kubernetes truncates or
/// rejects it. Deployments allow 253, labels allow 63; preview objects are
/// labelled with their own name, so stay within 63.
const MAX_NAME_LEN: usize = 63;
const MAX_APPLICATION_LEN: usize = 40;

/// Sanitize an application slug for use in a Kubernetes object name.
pub fn sanitize(application: &str) -> String {
    let mut output = String::with_capacity(application.len());
    let mut previous_dash = false;

    for character in application.chars() {
        if character.is_ascii_alphanumeric() {
            output.push(character.to_ascii_lowercase());
            previous_dash = false;
        } else if !previous_dash {
            output.push('-');
            previous_dash = true;
        }
    }

    let trimmed = output.trim_matches('-');
    let truncated = if trimmed.len() > MAX_APPLICATION_LEN {
        trimmed[..MAX_APPLICATION_LEN].trim_end_matches('-')
    } else {
        trimmed
    };

    if truncated.is_empty() {
        "app".to_string()
    } else {
        truncated.to_string()
    }
}

/// The `Environment` object name for a preview: `{application}-pr-{number}`.
pub fn environment_name(application: &str, pull_request: u64) -> String {
    let application = sanitize(application);
    let name = format!("{application}-pr-{pull_request}");

    if name.len() > MAX_NAME_LEN {
        name[..MAX_NAME_LEN].trim_end_matches('-').to_string()
    } else {
        name
    }
}

/// The hostname for a preview.
///
/// With a base host (`siren.local`) the preview is `pr-7.siren.local`. Without
/// one it falls back to `pr-7.{application}.stratus.local`.
pub fn host(base_host: Option<&str>, application: &str, pull_request: u64) -> String {
    let base = base_host
        .map(|host| host.split(':').next().unwrap_or(host))
        .map(str::trim)
        .filter(|host| !host.is_empty());

    match base {
        Some(base) => format!("pr-{pull_request}.{base}"),
        None => format!("pr-{pull_request}.{}.stratus.local", sanitize(application)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_dns_safe() {
        assert_eq!(environment_name("Siren", 7), "siren-pr-7");
        assert_eq!(environment_name("My App / API", 12), "my-app-api-pr-12");
        assert_eq!(environment_name("---", 1), "app-pr-1");
    }

    #[test]
    fn long_application_names_are_truncated() {
        let name = environment_name(&"a".repeat(80), 9);

        assert!(name.len() <= MAX_NAME_LEN);
        assert!(name.ends_with("-pr-9"));
    }

    #[test]
    fn hosts_prefix_the_base_host() {
        assert_eq!(host(Some("siren.local"), "siren", 7), "pr-7.siren.local");
        assert_eq!(host(Some("siren.local:8080"), "siren", 7), "pr-7.siren.local");
        assert_eq!(host(None, "Siren", 7), "pr-7.siren.stratus.local");
    }
}
