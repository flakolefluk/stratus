//! A browsable reference for the HTTP API, generated from the embedded
//! OpenAPI document.
//!
//! The spec is compiled into the binary so a self-hosted install can serve
//! `/api/openapi.yaml` and `/docs` without extra files or a CDN.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// The repository's OpenAPI document, embedded at build time.
pub const SPEC: &str = include_str!("../../../../packages/api/openapi.yaml");

const METHODS: &[&str] = &["get", "post", "put", "patch", "delete"];

pub struct Endpoint {
    pub method: &'static str,
    pub path: String,
    pub summary: String,
}

/// Parse the spec into groups keyed by the first tag (or `General`).
pub fn groups(spec: &Value) -> BTreeMap<String, Vec<Endpoint>> {
    let mut groups: BTreeMap<String, Vec<Endpoint>> = BTreeMap::new();
    let Some(paths) = spec.get("paths").and_then(Value::as_object) else {
        return groups;
    };

    for (path, item) in paths {
        let Some(operations) = item.as_object() else { continue };

        for (name, operation) in operations {
            let Some(method) = METHODS.iter().find(|candidate| **candidate == name.as_str()) else {
                continue;
            };

            // Tags when present, otherwise the first path segment, which
            // matches how this document groups resources.
            let tag = operation
                .get("tags")
                .and_then(Value::as_array)
                .and_then(|tags| tags.first())
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    path.trim_start_matches('/')
                        .split('/')
                        .next()
                        .filter(|segment| !segment.is_empty())
                        .unwrap_or("general")
                        .to_string()
                });
            let summary = operation
                .get("summary")
                .or_else(|| operation.get("operationId"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();

            groups.entry(tag).or_default().push(Endpoint {
                method,
                path: path.clone(),
                summary,
            });
        }
    }

    for endpoints in groups.values_mut() {
        endpoints.sort_by(|left, right| (&left.path, left.method).cmp(&(&right.path, right.method)));
    }

    groups
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Render the whole reference as one self-contained HTML page.
pub fn page(spec: &Value) -> String {
    let groups = groups(spec);
    let total = groups.values().map(Vec::len).sum::<usize>();
    let title = spec
        .pointer("/info/title")
        .and_then(Value::as_str)
        .unwrap_or("Stratus API");
    let version = spec.pointer("/info/version").and_then(Value::as_str).unwrap_or("");

    let mut body = String::new();
    for (tag, endpoints) in &groups {
        body.push_str(&format!(
            "<section><h2>{} <span class=\"count\">{}</span></h2><table>",
            escape(tag),
            endpoints.len()
        ));
        for endpoint in endpoints {
            body.push_str(&format!(
                "<tr><td class=\"method {}\">{}</td><td class=\"path\">{}</td><td>{}</td></tr>",
                endpoint.method,
                endpoint.method.to_ascii_uppercase(),
                escape(&endpoint.path),
                escape(&endpoint.summary),
            ));
        }
        body.push_str("</table></section>");
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} {version}</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ font-family: ui-sans-serif, system-ui, -apple-system, sans-serif; margin: 0; padding: 2rem; line-height: 1.5; }}
  main {{ max-width: 72rem; margin: 0 auto; }}
  h1 {{ margin: 0 0 0.25rem; font-size: 1.9rem; }}
  .meta {{ color: #6b7280; margin: 0 0 2rem; }}
  section {{ margin-bottom: 2.5rem; }}
  h2 {{ font-size: 1.15rem; border-bottom: 1px solid #d1d5db; padding-bottom: 0.35rem; }}
  .count {{ color: #6b7280; font-size: 0.85rem; font-weight: 400; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 0.9rem; }}
  td {{ padding: 0.35rem 0.5rem; vertical-align: top; border-bottom: 1px solid #e5e7eb; }}
  .method {{ width: 5rem; font-family: ui-monospace, monospace; font-size: 0.75rem; font-weight: 600; }}
  .method.get {{ color: #047857; }}
  .method.post {{ color: #1d4ed8; }}
  .method.put, .method.patch {{ color: #b45309; }}
  .method.delete {{ color: #b91c1c; }}
  .path {{ font-family: ui-monospace, monospace; white-space: nowrap; }}
  code {{ font-family: ui-monospace, monospace; }}
</style>
</head>
<body><main>
<h1>{title}</h1>
<p class="meta">{version} · {total} operations · <a href="/docs/openapi.yaml">OpenAPI document</a></p>
{body}
</main></body></html>"#
    )
}

/// Minimal OpenAPI shell for tests and tooling: the parsed document.
pub fn document() -> Value {
    serde_yaml::from_str(SPEC).unwrap_or_else(|_| json!({ "paths": {} }))
}

#[cfg(test)]
mod tests {
    use super::{document, groups, page};

    #[test]
    fn parses_the_embedded_spec() {
        let spec = document();
        let endpoints = groups(&spec).values().map(Vec::len).sum::<usize>();

        assert!(spec.get("paths").is_some());
        assert!(endpoints > 200, "expected the full surface, got {endpoints}");
    }

    #[test]
    fn renders_paths_and_methods() {
        let html = page(&document());

        assert!(html.contains("/environments/{environment}/purge-cache"));
        assert!(html.contains("DELETE"));
        assert!(html.contains("OpenAPI document"));
    }
}
