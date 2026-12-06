//! `.env` file import and export for non-secret environment variables.

use std::collections::BTreeMap;

/// Parse `KEY=value` lines. Blank lines and `#` comments are ignored, an
/// optional `export ` prefix is stripped, and matching single or double quotes
/// around the value are removed.
pub fn parse(content: &str) -> Result<BTreeMap<String, String>, String> {
    let mut variables = BTreeMap::new();

    for (index, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("line {}: expected KEY=value", index + 1));
        };

        let key = key.trim();
        if key.is_empty() {
            return Err(format!("line {}: empty key", index + 1));
        }

        variables.insert(key.to_string(), unquote(value.trim()));
    }

    Ok(variables)
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if first == b'"' && last == b'"' {
            return value[1..value.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\");
        }
        if first == b'\'' && last == b'\'' {
            return value[1..value.len() - 1].to_string();
        }
    }

    value.to_string()
}

/// Render a sorted `.env` file, quoting values that would not round-trip bare.
pub fn render(variables: &BTreeMap<String, String>) -> String {
    let mut output = String::new();

    for (key, value) in variables {
        let needs_quotes = value.is_empty() || value.contains([' ', '#', '"', '\'', '\n', '\r', '\t']);

        if needs_quotes {
            output.push_str(&format!(
                "{key}=\"{}\"\n",
                value.replace('\\', "\\\\").replace('"', "\\\"")
            ));
        } else {
            output.push_str(&format!("{key}={value}\n"));
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comments_exports_and_quotes() {
        let variables = parse(
            "# comment\n\
             APP_ENV=production\n\
             export QUEUE=default\n\
             SPACED=\"hello world\"\n\
             SINGLE='a b'\n\
             \n\
             EMPTY=\n",
        )
        .expect("parsed");

        assert_eq!(variables.get("APP_ENV").map(String::as_str), Some("production"));
        assert_eq!(variables.get("QUEUE").map(String::as_str), Some("default"));
        assert_eq!(variables.get("SPACED").map(String::as_str), Some("hello world"));
        assert_eq!(variables.get("SINGLE").map(String::as_str), Some("a b"));
        assert_eq!(variables.get("EMPTY").map(String::as_str), Some(""));
    }

    #[test]
    fn rejects_lines_without_an_equals_sign() {
        assert!(parse("APP_ENV=production\nbroken line").is_err());
        assert!(parse("=value").is_err());
    }

    #[test]
    fn renders_and_round_trips() {
        let variables = BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("GREETING".to_string(), "hello world".to_string()),
            ("QUOTED".to_string(), "say \"hi\"".to_string()),
        ]);

        let rendered = render(&variables);
        assert!(rendered.contains("APP_ENV=production"));
        assert!(rendered.contains("GREETING=\"hello world\""));

        assert_eq!(parse(&rendered).expect("round trip"), variables);
    }
}
