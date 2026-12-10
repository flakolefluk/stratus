#!/usr/bin/env python3
"""Generate the Rust API client from packages/api/openapi.yaml.

The OpenAPI document is YAML; convert it with Ruby (already required by the
repository's YAML check) and then emit one async method per operation. Methods
take path parameters and an optional JSON body and return `serde_json::Value`,
which keeps the generator honest without reimplementing every schema.
"""

from __future__ import annotations

import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SPEC = ROOT / "packages" / "api" / "openapi.yaml"
OUT = ROOT / "packages" / "api-client" / "rust" / "src" / "lib.rs"

KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final",
    "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}


def snake(name: str) -> str:
    value = re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
    value = re.sub(r"[^a-z0-9_]", "_", value)
    value = re.sub(r"_+", "_", value).strip("_")
    if not value or value[0].isdigit():
        value = f"op_{value}"
    if value in KEYWORDS:
        value = f"{value}_"
    return value


def rust_ident(name: str) -> str:
    value = re.sub(r"[^A-Za-z0-9_]", "_", name)
    if not value or value[0].isdigit():
        value = f"p_{value}"
    if value in KEYWORDS:
        value = f"{value}_"
    return value


def load_spec() -> dict:
    converted = subprocess.run(
        [
            "ruby",
            "-ryaml",
            "-rjson",
            "-e",
            "puts YAML.safe_load(File.read(ARGV[0]), aliases: true).to_json",
            str(SPEC),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(converted.stdout)


def method_for(path: str, method: str, operation: dict, path_parameters: list[dict]) -> str | None:
    operation_id = operation.get("operationId")
    if not operation_id:
        return None

    name = snake(operation_id)
    params = list(path_parameters) + list(operation.get("parameters") or [])
    query_params = [p for p in params if p.get("in") == "query"]
    has_body = bool(operation.get("requestBody"))
    # Infer path parameters from the template: OpenAPI often references them
    # through `$ref`, and every one is a string in this API.
    path_params = re.findall(r"\{([^}]+)\}", path)

    args = [f"{rust_ident(name)}: &str" for name in path_params]
    if query_params:
        args.append("query: &[(&str, &str)]")
    if has_body:
        args.append("body: &serde_json::Value")
    signature = f"    pub async fn {name}(&self, {', '.join(args)}) -> Result<serde_json::Value, Error> {{" if args else f"    pub async fn {name}(&self) -> Result<serde_json::Value, Error> {{"

    path_literal = path.replace("{", "{").replace("}", "}")
    if path_params:
        # Move path params into format! arguments.
        expression = path
        for param in path_params:
            ident = rust_ident(param)
            expression = expression.replace("{" + param + "}", "{" + ident + "}")
        path_expr = f"format!(\"{expression}\")"
    else:
        path_expr = f'"{path_literal}"'

    query_expr = "query" if query_params else "&[]"
    body_expr = "Some(body)" if has_body else "None"
    summary = (operation.get("summary") or "").replace("\n", " ")

    return "\n".join(
        [
            f"    /// {summary}" if summary else "    /// Generated operation.",
            signature,
            f'        self.request("{method.upper()}", &{path_expr}, {query_expr}, {body_expr})',
            "            .await",
            "    }",
        ]
    )


def main() -> int:
    spec = load_spec()
    methods = []
    seen = set()
    for path, operations in sorted(spec.get("paths", {}).items()):
        path_parameters = operations.get("parameters") or []
        for method, operation in operations.items():
            if method.lower() not in {"get", "post", "put", "patch", "delete"}:
                continue
            generated = method_for(path, method, operation, path_parameters)
            if generated is None:
                continue
            name = snake(operation.get("operationId", ""))
            if name in seen:
                continue
            seen.add(name)
            methods.append(generated)

    source = f'''//! Generated Stratus API client.
//!
//! Regenerate with `python3 packages/api-client/generate-rust.py`; do not edit
//! this file by hand. Methods return `serde_json::Value` so every operation in
//! `packages/api/openapi.yaml` is reachable from Rust.

use serde_json::Value;

#[derive(Debug)]
pub struct Error {{
    pub status: u16,
    pub body: String,
}}

impl std::fmt::Display for Error {{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{
        write!(formatter, "Stratus API {{}}: {{}}", self.status, self.body)
    }}
}}

impl std::error::Error for Error {{}}

pub struct Client {{
    base_url: String,
    token: String,
    http: reqwest::Client,
}}

impl Client {{
    /// `base_url` is the control-plane origin (no `/api` suffix required).
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {{
        Self {{
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into(),
            http: reqwest::Client::new(),
        }}
    }}

    async fn request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value, Error> {{
        let mut url = format!("{{}}/api{{}}", self.base_url, path);
        if !query.is_empty() {{
            let encoded = query
                .iter()
                .map(|(key, value)| format!("{{}}={{}}", encode(key), encode(value)))
                .collect::<Vec<_>>()
                .join("&");
            url.push('?');
            url.push_str(&encoded);
        }}

        let mut request = self
            .http
            .request(method_of(method), url)
            .header("authorization", format!("Bearer {{}}", self.token))
            .header("accept", "application/json");
        if let Some(body) = body {{
            request = request
                .header("content-type", "application/json")
                .body(serde_json::to_vec(body).expect("JSON body"));
        }}

        let response = request.send().await.map_err(|error| Error {{
            status: 0,
            body: error.to_string(),
        }})?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {{
            return Err(Error {{ status, body: text }});
        }}
        if text.is_empty() {{
            return Ok(Value::Null);
        }}

        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }}

{chr(10).join(methods)}
}}

fn method_of(value: &str) -> reqwest::Method {{
    match value {{
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        _ => reqwest::Method::GET,
    }}
}}

fn encode(value: &str) -> String {{
    value
        .bytes()
        .map(|byte| match byte {{
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {{
                (byte as char).to_string()
            }}
            _ => format!("%{{byte:02X}}"),
        }})
        .collect()
}}
'''
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(source)
    print(f"generated {len(methods)} methods into {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
