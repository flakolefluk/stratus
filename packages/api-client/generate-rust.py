#!/usr/bin/env python3
"""Generate the Rust API client from packages/api/openapi.yaml.

The OpenAPI document is YAML; convert it with Ruby (already required by the
repository's YAML check) and then emit one async method per operation. Methods
with a JSON response schema return a generated model; the rest keep
`serde_json::Value` so every operation stays reachable.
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

PRIMITIVES = {
    "string": "String",
    "integer": "i64",
    "number": "f64",
    "boolean": "bool",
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


def ref_name(schema: dict) -> str:
    reference = schema.get("$ref", "")
    name = reference.rsplit("/", 1)[-1]
    return rust_ident(name)


def is_nullable(schema: dict) -> bool:
    if schema.get("nullable") is True:
        return True
    value_type = schema.get("type")
    return isinstance(value_type, list) and "null" in value_type


def rust_type(schema: dict) -> str:
    if "$ref" in schema:
        return ref_name(schema)
    value_type = schema.get("type")
    if isinstance(value_type, list):
        variants = [variant for variant in value_type if variant != "null"]
        if not variants:
            return "serde_json::Value"
        return rust_type({**schema, "type": variants[0]})
    if value_type == "array":
        return f"Vec<{rust_type(schema.get('items') or {})}>"
    if value_type in PRIMITIVES:
        return PRIMITIVES[value_type]
    return "serde_json::Value"


def response_schema(operation: dict) -> dict | None:
    for code in ("200", "201", "202"):
        response = (operation.get("responses") or {}).get(code)
        if not isinstance(response, dict):
            continue
        content = (response.get("content") or {}).get("application/json")
        if content and content.get("schema"):
            return content["schema"]
    return None


def collect_schemas(operations: list[dict], components: dict) -> dict[str, dict]:
    """Every component reachable from a response schema, in dependency order."""
    pending = [response_schema(operation) for operation in operations]
    collected: dict[str, dict] = {}

    def visit(schema: dict | None) -> None:
        if not schema:
            return
        if "$ref" in schema:
            name = ref_name(schema)
            if name in collected:
                return
            target = components.get(name)
            if not isinstance(target, dict):
                return
            collected[name] = target
            visit(target)
            return
        visit(schema.get("items"))
        for property_schema in (schema.get("properties") or {}).values():
            visit(property_schema)

    for schema in pending:
        visit(schema)
    return collected


def struct_for(name: str, schema: dict) -> str | None:
    if schema.get("type") not in (None, "object"):
        return None
    required = set(schema.get("required") or [])
    fields = []
    for field, property_schema in (schema.get("properties") or {}).items():
        field_name = rust_ident(field)
        optional = field not in required or is_nullable(property_schema)
        field_type = rust_type(property_schema)
        if optional:
            field_type = f"Option<{field_type}>"
        if field_name != field:
            fields.append(f'    #[serde(rename = "{field}")]')
        fields.append(f"    pub {field_name}: {field_type},")
    if not fields:
        return None
    lines = [
        "#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]",
        f"pub struct {name} {{",
        *fields,
        "}",
    ]
    return "\n".join(lines)


def method_for(
    path: str,
    method: str,
    operation: dict,
    path_parameters: list[dict],
) -> str | None:
    operation_id = operation.get("operationId")
    if not operation_id:
        return None

    name = snake(operation_id)
    params = list(path_parameters) + list(operation.get("parameters") or [])
    query_params = [p for p in params if p.get("in") == "query"]
    has_body = bool(operation.get("requestBody"))
    path_params = re.findall(r"\{([^}]+)\}", path)

    args = [f"{rust_ident(name)}: &str" for name in path_params]
    if query_params:
        args.append("query: &[(&str, &str)]")
    if has_body:
        args.append("body: &serde_json::Value")
    response = response_schema(operation)
    return_type = rust_type(response) if response else "serde_json::Value"
    signature = (
        f"    pub async fn {name}(&self, {', '.join(args)}) -> Result<{return_type}, Error> {{"
        if args
        else f"    pub async fn {name}(&self) -> Result<{return_type}, Error> {{"
    )

    if path_params:
        expression = path
        for param in path_params:
            ident = rust_ident(param)
            expression = expression.replace("{" + param + "}", "{" + ident + "}")
        path_expr = f'format!("{expression}")'
    else:
        path_expr = f'"{path}"'

    query_expr = "query" if query_params else "&[]"
    body_expr = "Some(body)" if has_body else "None"
    summary = (operation.get("summary") or "").replace("\n", " ")
    call = "self.request" if response else "self.request_value"

    return "\n".join(
        [
            f"    /// {summary}" if summary else "    /// Generated operation.",
            signature,
            f'        {call}("{method.upper()}", &{path_expr}, {query_expr}, {body_expr})',
            "            .await",
            "    }",
        ]
    )


def main() -> int:
    spec = load_spec()
    components = (spec.get("components") or {}).get("schemas") or {}
    methods = []
    operations = []
    seen = set()
    for path, operations_for_path in sorted(spec.get("paths", {}).items()):
        path_parameters = operations_for_path.get("parameters") or []
        for method, operation in operations_for_path.items():
            if method.lower() not in {"get", "post", "put", "patch", "delete"}:
                continue
            name = snake(operation.get("operationId", ""))
            if not operation.get("operationId") or name in seen:
                continue
            seen.add(name)
            operations.append(operation)
            generated = method_for(path, method, operation, path_parameters)
            if generated is not None:
                methods.append(generated)

    schemas = collect_schemas(operations, components)
    structs = [struct_for(name, schema) for name, schema in schemas.items()]
    structs = [struct for struct in structs if struct]

    source = f'''//! Generated Stratus API client.
//!
//! Regenerate with `python3 packages/api-client/generate-rust.py`; do not edit
//! this file by hand. Operations with a JSON response schema return a generated
//! model; the rest return `serde_json::Value` so the whole API stays reachable.

{chr(10).join(structs)}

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

    async fn request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<T, Error> {{
        let text = self.send(method, path, query, body).await?;
        serde_json::from_str(&text).map_err(|error| Error {{
            status: 0,
            body: format!("could not decode the response: {{error}}"),
        }})
    }}

    async fn request_value(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, Error> {{
        let text = self.send(method, path, query, body).await?;
        if text.is_empty() {{
            return Ok(serde_json::Value::Null);
        }}
        Ok(serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)))
    }}

    async fn send(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<String, Error> {{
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
        Ok(text)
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
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{{byte:02X}}"),
        }})
        .collect()
}}
'''
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(source)
    print(f"generated {len(methods)} methods and {len(structs)} models into {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
