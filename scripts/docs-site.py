#!/usr/bin/env python3
"""Build a versioned static documentation site and per-release changelog.

The site is dependency-free and deterministic: it reads `docs/**/*.md`,
`README.md`, `CHANGELOG.md`, and the repository metadata, renders self-contained
HTML pages with a sidebar, and writes them under `<output>/<version>/`. A root
`versions.json` and index list every built version; `--archive` writes a
reproducible tarball ready to attach to a release or extract on a host.

Usage:
    python3 scripts/docs-site.py --version 0.1.0 --output dist/docs
    python3 scripts/docs-site.py --version 0.1.0 --output dist/docs \
        --archive dist/stratus-docs-0.1.0.tar.gz
    python3 scripts/docs-site.py --check
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import html
import io
import json
import pathlib
import posixpath
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = "1.0"
REPO_URL = "https://github.com/stratus-cloud/stratus"
ROOT_PAGES = ("README.md", "CONTRIBUTING.md", "SECURITY.md", "CODE_OF_CONDUCT.md")
CHANGELOG = "CHANGELOG.md"

CSS = """
:root { color-scheme: light dark; --fg: #1b1f24; --muted: #57606a; --bg: #ffffff;
  --panel: #f6f8fa; --border: #d0d7de; --link: #0969da; }
@media (prefers-color-scheme: dark) {
  :root { --fg: #e6edf3; --muted: #9da7b3; --bg: #0d1117; --panel: #161b22;
    --border: #30363d; --link: #58a6ff; }
}
* { box-sizing: border-box; }
body { margin: 0; color: var(--fg); background: var(--bg);
  font: 16px/1.55 -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }
a { color: var(--link); text-decoration: none; }
a:hover { text-decoration: underline; }
.layout { display: grid; grid-template-columns: 290px minmax(0, 1fr); min-height: 100vh; }
nav.sidebar { background: var(--panel); border-right: 1px solid var(--border);
  padding: 20px 16px; overflow-y: auto; position: sticky; top: 0; max-height: 100vh; }
nav.sidebar .brand { font-size: 20px; font-weight: 700; margin-bottom: 4px; }
nav.sidebar .version { color: var(--muted); font-size: 13px; margin-bottom: 14px; }
nav.sidebar h2 { font-size: 12px; text-transform: uppercase; letter-spacing: .06em;
  color: var(--muted); margin: 18px 0 6px; }
nav.sidebar ul { list-style: none; margin: 0; padding: 0; }
nav.sidebar li { margin: 2px 0; font-size: 14px; }
nav.sidebar li a { display: block; padding: 3px 6px; border-radius: 5px; color: var(--fg); }
nav.sidebar li a:hover { background: var(--bg); text-decoration: none; }
nav.sidebar li a.active { background: var(--bg); color: var(--link); font-weight: 600; }
nav.sidebar .links { margin-top: 16px; border-top: 1px solid var(--border); padding-top: 12px; }
nav.sidebar .links a { display: block; font-size: 14px; padding: 2px 6px; }
main { padding: 28px 40px 64px; max-width: 1040px; }
main.home h1 { font-size: 34px; }
.banner { border: 1px solid var(--border); background: var(--panel); border-radius: 8px;
  padding: 10px 14px; color: var(--muted); font-size: 14px; margin-bottom: 20px; }
.banner strong { color: var(--fg); }
article h1, article h2, article h3, article h4 { line-height: 1.25; margin: 1.4em 0 .5em; }
article h1 { font-size: 30px; border-bottom: 1px solid var(--border); padding-bottom: 8px; }
article h2 { font-size: 23px; border-bottom: 1px solid var(--border); padding-bottom: 6px; }
article h3 { font-size: 19px; }
article p, article li { overflow-wrap: anywhere; }
article code { background: var(--panel); border: 1px solid var(--border); border-radius: 4px;
  padding: 1px 5px; font: 13px/1.45 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
article pre { background: var(--panel); border: 1px solid var(--border); border-radius: 8px;
  padding: 14px 16px; overflow-x: auto; }
article pre code { background: none; border: 0; padding: 0; }
article blockquote { margin: 1em 0; padding: 0 16px; border-left: 4px solid var(--border);
  color: var(--muted); }
article table { border-collapse: collapse; width: 100%; margin: 1em 0; font-size: 14px; }
article th, article td { border: 1px solid var(--border); padding: 6px 10px;
  vertical-align: top; text-align: left; }
article th { background: var(--panel); }
article img { max-width: 100%; }
article hr { border: 0; border-top: 1px solid var(--border); margin: 2em 0; }
.cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; margin: 18px 0 26px; }
.card { border: 1px solid var(--border); border-radius: 8px; padding: 14px; background: var(--panel); }
.card strong { display: block; margin-bottom: 4px; }
.doc-list { columns: 2 300px; }
.doc-list li { break-inside: avoid; }
footer { margin-top: 48px; color: var(--muted); font-size: 13px; border-top: 1px solid var(--border); padding-top: 12px; }
@media (max-width: 820px) {
  .layout { grid-template-columns: 1fr; }
  nav.sidebar { position: static; max-height: none; border-right: 0; border-bottom: 1px solid var(--border); }
  main { padding: 20px 18px 48px; }
}
""".strip()

ITEM_RE = re.compile(r"^(\s*)([-*+]|\d+[.)])\s+(.*)$")
HEADING_RE = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
TABLE_SEP_RE = re.compile(r"^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?\s*$")
FENCE_RE = re.compile(r"^\s*```")

PAGE_TEMPLATE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — Stratus {version} docs</title>
<style>{css}</style>
</head>
<body>
<div class="layout">
<nav class="sidebar" aria-label="Documentation">
<div class="brand">Stratus</div>
<div class="version">v{version} · {date}</div>
{nav}
<div class="links">
<a href="{home_href}">Documentation home</a>
<a href="{changelog_href}">Changelog</a>
<a href="{versions_href}">All versions</a>
</div>
</nav>
<main class="{main_class}">
{content}
<footer>Stratus v{version} docs · {commit} · {date}</footer>
</main>
</div>
</body>
</html>
"""


def escape(text: str) -> str:
    return html.escape(text, quote=True)


def slugify(text: str) -> str:
    text = re.sub(r"`([^`]*)`", r"\1", text)
    text = text.strip().lower()
    text = re.sub(r"[^a-z0-9 _-]+", "", text)
    text = re.sub(r"[\s_]+", "-", text)
    return re.sub(r"-+", "-", text).strip("-") or "section"


def git_meta(root: pathlib.Path, commit: str | None, date: str | None) -> tuple[str, str]:
    if commit is None:
        try:
            commit = subprocess.run(
                ["git", "-C", str(root), "rev-parse", "HEAD"],
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip() or "unknown"
        except (OSError, subprocess.CalledProcessError):
            commit = "unknown"
    if date is None:
        try:
            date = subprocess.run(
                ["git", "-C", str(root), "log", "-1", "--format=%cs", "HEAD"],
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip() or "unknown"
        except (OSError, subprocess.CalledProcessError):
            date = "unknown"
    return commit, date


class Converter:
    def __init__(self, root: pathlib.Path, page_map: dict[str, str], out_path: str, source: str):
        self.root = root
        self.page_map = page_map
        self.out_path = out_path
        self.source = source
        self.missing: list[tuple[str, str]] = []
        self.ids: dict[str, set[str]] = {}
        self.used_ids: set[str] = set()

    def unique_id(self, slug: str) -> str:
        candidate = slug
        counter = 2
        while candidate in self.used_ids:
            candidate = "{}-{}".format(slug, counter)
            counter += 1
        self.used_ids.add(candidate)
        return candidate

    def repo_link(self, url: str, anchor: str) -> str | None:
        if url.startswith(("http://", "https://", "mailto:", "//")):
            return None
        if not url or url.startswith("#"):
            return None
        path_only = url.split("#", 1)[0]
        if not path_only:
            return None
        if path_only.startswith("/"):
            return None
        target = posixpath.normpath(posixpath.join(posixpath.dirname(self.source), path_only))
        if target.startswith("../"):
            return None
        fragment = "#" + anchor if anchor else ""
        return (target, fragment)

    def resolve_link(self, raw_url: str) -> str:
        url = html.unescape(raw_url.strip())
        path_only, _, anchor = url.partition("#")
        suffix = "#" + anchor if anchor else ""
        if not path_only:
            return "#" + anchor if anchor else url
        if path_only.startswith(("http://", "https://", "mailto:", "//")):
            return escape(url)
        resolved = self.repo_link(url, anchor)
        if resolved is None:
            return escape(url)
        target, fragment = resolved
        candidates = [target]
        if not target.endswith(".md"):
            candidates.append(target + ".md")
        for candidate in candidates:
            if candidate in self.page_map:
                destination = self.page_map[candidate]
                href = posixpath.relpath(destination, posixpath.dirname(self.out_path) or ".")
                return escape(href + suffix)
        if target.endswith(".md") or target.startswith("docs/") or target.startswith("adr/"):
            self.missing.append((self.source, raw_url))
            return escape(url)
        if (self.root / target).exists():
            return escape("{}/blob/main/{}{}".format(REPO_URL, target, suffix))
        return escape(url)

    def inline(self, text: str) -> str:
        placeholders: list[str] = []

        def stash(fragment: str) -> str:
            placeholders.append(fragment)
            return "\x00{}\x00".format(len(placeholders) - 1)

        def code_span(match: re.Match[str]) -> str:
            return stash("<code>{}</code>".format(escape(match.group(1))))

        text = re.sub(r"`([^`\n]+)`", code_span, text)

        def raw_autolink(match: re.Match[str]) -> str:
            url = match.group(1)
            return stash('<a href="{}">{}</a>'.format(escape(url), escape(url)))

        text = re.sub(r"<(https?://[^>\s]+)>", raw_autolink, text)
        text = escape(text)

        def image(match: re.Match[str]) -> str:
            alt = match.group(1)
            src = match.group(2)
            return stash('<img src="{}" alt="{}" loading="lazy">'.format(escape(src), alt))

        text = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)", image, text)

        def link(match: re.Match[str]) -> str:
            label = match.group(1)
            target = match.group(2)
            href = self.resolve_link(target)
            return stash('<a href="{}">{}</a>'.format(href, label))

        text = re.sub(r"\[([^\]]+)\]\(([^)\n]+)\)", link, text)
        text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
        text = re.sub(r"__([^_]+)__", r"<strong>\1</strong>", text)
        text = re.sub(r"~~([^~]+)~~", r"<del>\1</del>", text)
        for index, fragment in enumerate(placeholders):
            text = text.replace("\x00{}\x00".format(index), fragment)
        return text

    def render_list(self, block: list[str]) -> str:
        items: list[dict] = []
        for raw in block:
            match = ITEM_RE.match(raw)
            if match:
                indent = len(match.group(1).expandtabs(4))
                ordered = match.group(2)[0].isdigit()
                items.append({"indent": indent, "ordered": ordered, "text": match.group(3).strip(), "children": []})
            elif items:
                items[-1]["text"] += " " + raw.strip()
        root: list[dict] = []
        stack: list[tuple[int, list[dict]]] = [(-1, root)]
        for item in items:
            while len(stack) > 1 and stack[-1][0] >= item["indent"]:
                stack.pop()
            if stack[-1][0] >= item["indent"]:
                stack = [(-1, root)]
            stack[-1][1].append(item)
            stack.append((item["indent"], item["children"]))

        def emit(nodes: list[dict]) -> str:
            out: list[str] = []
            index = 0
            while index < len(nodes):
                ordered = nodes[index]["ordered"]
                group: list[dict] = []
                while index < len(nodes) and nodes[index]["ordered"] == ordered:
                    group.append(nodes[index])
                    index += 1
                tag = "ol" if ordered else "ul"
                out.append("<{}>".format(tag))
                for node in group:
                    children = emit(node["children"]) if node["children"] else ""
                    out.append("<li>{}{}</li>".format(self.inline(node["text"]), children))
                out.append("</{}>".format(tag))
            return "".join(out)

        return emit(root)

    @staticmethod
    def table_cells(line: str) -> list[str]:
        stripped = line.strip()
        if stripped.startswith("|"):
            stripped = stripped[1:]
        if stripped.endswith("|"):
            stripped = stripped[:-1]
        return [cell.strip() for cell in re.split(r"(?<!\\)\|", stripped)]

    def render_table(self, header: str, separator: str, rows: list[str]) -> str:
        head = self.table_cells(header)
        aligns = []
        for cell in self.table_cells(separator):
            cell = cell.strip()
            if cell.startswith(":") and cell.endswith(":"):
                aligns.append("center")
            elif cell.endswith(":"):
                aligns.append("right")
            else:
                aligns.append("left")
        out = ["<table><thead><tr>"]
        for index, cell in enumerate(head):
            align = aligns[index] if index < len(aligns) else "left"
            out.append('<th style="text-align:{}">{}</th>'.format(align, self.inline(cell)))
        out.append("</tr></thead><tbody>")
        for row in rows:
            cells = self.table_cells(row)
            out.append("<tr>")
            for index in range(len(head)):
                cell = cells[index] if index < len(cells) else ""
                align = aligns[index] if index < len(aligns) else "left"
                out.append('<td style="text-align:{}">{}</td>'.format(align, self.inline(cell)))
            out.append("</tr>")
        out.append("</tbody></table>")
        return "".join(out)

    @staticmethod
    def is_block_start(line: str, next_line: str | None) -> bool:
        if not line.strip():
            return True
        if FENCE_RE.match(line) or HEADING_RE.match(line) or line.lstrip().startswith(">"):
            return True
        if ITEM_RE.match(line):
            return True
        if re.match(r"^\s*([-*_])(\s*\1){2,}\s*$", line):
            return True
        if "|" in line and next_line is not None and TABLE_SEP_RE.match(next_line):
            return True
        return False

    def render(self, markdown: str) -> str:
        text = markdown.replace("\r\n", "\n").replace("\r", "\n")
        text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
        lines = text.split("\n")
        out: list[str] = []
        index = 0
        while index < len(lines):
            line = lines[index]
            if not line.strip():
                index += 1
                continue
            if FENCE_RE.match(line):
                language = line.strip()[3:].strip().split()[0] if line.strip()[3:].strip() else ""
                language = re.sub(r"[^A-Za-z0-9_+-]", "", language)
                index += 1
                code_lines: list[str] = []
                while index < len(lines) and not FENCE_RE.match(lines[index]):
                    code_lines.append(lines[index])
                    index += 1
                if index < len(lines):
                    index += 1
                attr = ' class="language-{}"'.format(language) if language else ""
                out.append("<pre><code{}>{}</code></pre>".format(attr, escape("\n".join(code_lines))))
                continue
            heading = HEADING_RE.match(line)
            if heading:
                level = len(heading.group(1))
                raw_title = heading.group(2)
                plain = re.sub(r"`([^`]*)`", r"\1", raw_title)
                plain = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", plain)
                anchor = self.unique_id(slugify(plain))
                out.append('<h{} id="{}">{}</h{}>'.format(level, anchor, self.inline(raw_title), level))
                index += 1
                continue
            if re.match(r"^\s*([-*_])(\s*\1){2,}\s*$", line):
                out.append("<hr>")
                index += 1
                continue
            next_line = lines[index + 1] if index + 1 < len(lines) else None
            if "|" in line and next_line is not None and TABLE_SEP_RE.match(next_line):
                header = line
                separator = next_line
                index += 2
                rows: list[str] = []
                while index < len(lines) and lines[index].strip() and "|" in lines[index]:
                    rows.append(lines[index])
                    index += 1
                out.append(self.render_table(header, separator, rows))
                continue
            if line.lstrip().startswith(">"):
                quote_lines: list[str] = []
                while index < len(lines) and lines[index].lstrip().startswith(">"):
                    stripped = lines[index].lstrip()[1:]
                    quote_lines.append(stripped[1:] if stripped.startswith(" ") else stripped)
                    index += 1
                out.append("<blockquote>{}</blockquote>".format(self.render("\n".join(quote_lines))))
                continue
            if ITEM_RE.match(line):
                block: list[str] = []
                while index < len(lines):
                    current = lines[index]
                    if ITEM_RE.match(current):
                        block.append(current)
                        index += 1
                        continue
                    if not current.strip():
                        break
                    following = lines[index + 1] if index + 1 < len(lines) else None
                    if current[:1].isspace() and not self.is_block_start(current, following):
                        block.append(current)
                        index += 1
                        continue
                    break
                out.append(self.render_list(block))
                continue
            paragraph: list[str] = []
            while index < len(lines):
                current = lines[index]
                following = lines[index + 1] if index + 1 < len(lines) else None
                if paragraph and self.is_block_start(current, following):
                    break
                if not paragraph and self.is_block_start(current, following):
                    break
                paragraph.append(current.strip())
                index += 1
            if paragraph:
                out.append("<p>{}</p>".format(self.inline(" ".join(paragraph))))
            else:
                index += 1
        return "\n".join(out)


def collect_sources(root: pathlib.Path, docs_dir: pathlib.Path) -> list[dict]:
    entries: list[dict] = []
    for path in sorted(docs_dir.glob("*.md")):
        rel = path.relative_to(root).as_posix()
        entries.append(
            {
                "path": path,
                "rel": rel,
                "out": path.stem + ".html",
                "group": "docs",
            }
        )
    adr_dir = docs_dir / "adr"
    if adr_dir.is_dir():
        for path in sorted(adr_dir.glob("*.md")):
            rel = path.relative_to(root).as_posix()
            entries.append(
                {
                    "path": path,
                    "rel": rel,
                    "out": "adr/" + path.stem + ".html",
                    "group": "adr",
                }
            )
    for name in ROOT_PAGES:
        path = root / name
        if path.is_file():
            stem = path.stem.lower()
            entries.append(
                {
                    "path": path,
                    "rel": name,
                    "out": ("readme.html" if name == "README.md" else stem + ".html"),
                    "group": "root",
                }
            )
    changelog = root / CHANGELOG
    if changelog.is_file():
        entries.append(
            {
                "path": changelog,
                "rel": CHANGELOG,
                "out": "changelog.html",
                "group": "changelog",
            }
        )
    return entries


def page_title(markdown: str, fallback: str) -> str:
    for line in markdown.splitlines():
        match = HEADING_RE.match(line)
        if match and len(match.group(1)) == 1:
            title = re.sub(r"`([^`]*)`", r"\1", match.group(2))
            title = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", title)
            return title.strip()
    return fallback


def href_from(current: str, target: str) -> str:
    return posixpath.relpath(target, posixpath.dirname(current) or ".")


def build_nav(entries: list[dict], titles: dict[str, str], current: str) -> str:
    def group(name: str, heading: str) -> str:
        items = [entry for entry in entries if entry["group"] == name]
        if not items:
            return ""
        links = []
        for entry in items:
            active = ' class="active"' if entry["out"] == current else ""
            label = escape(titles[entry["rel"]])
            links.append(
                '<li><a href="{}"{}>{}</a></li>'.format(
                    escape(href_from(current, entry["out"])), active, label
                )
            )
        return "<h2>{}</h2><ul>{}</ul>".format(heading, "".join(links))

    parts = [group("root", "Project"), group("docs", "Documentation"), group("adr", "Decisions")]
    return "\n".join(part for part in parts if part)


def render_home(
    version: str,
    commit: str,
    date: str,
    entries: list[dict],
    titles: dict[str, str],
    nav: str,
) -> str:
    docs = [entry for entry in entries if entry["group"] == "docs"]
    adrs = [entry for entry in entries if entry["group"] == "adr"]
    cards = [
        ("12-first-install.md", "Install", "Install Stratus on Kubernetes with Helm."),
        ("13-agent-quickstart.md", "Agent quickstart", "Connect an external agent with a scoped token."),
        ("14-agent-fleet-operations.md", "Fleet operations", "Operate agent tokens, approvals, and usage."),
        ("28-upgrade-guide.md", "Upgrade guide", "Compatibility, rollback, and upgrade checks."),
        ("18-release-notes.md", "Release notes", "Highlights and compatibility notes for this release."),
        ("changelog.html", "Changelog", "Per-release commit changelog."),
    ]
    card_html = []
    for target, title, description in cards:
        if target.endswith(".html"):
            href = target
        else:
            match = next((entry for entry in entries if entry["rel"].endswith(target)), None)
            if match is None:
                continue
            href = match["out"]
        card_html.append(
            '<div class="card"><strong><a href="{}">{}</a></strong>{}</div>'.format(
                escape(href), escape(title), escape(description)
            )
        )
    doc_list = "".join(
        '<li><a href="{}">{}</a></li>'.format(escape(entry["out"]), escape(titles[entry["rel"]]))
        for entry in docs
    )
    adr_list = "".join(
        '<li><a href="{}">{}</a></li>'.format(escape(entry["out"]), escape(titles[entry["rel"]]))
        for entry in adrs
    )
    content = (
        '<div class="banner"><strong>Stratus v{version}</strong> · built from {commit} · {date}'
        ' · <a href="changelog.html">changelog</a></div>'
        "<h1>Stratus documentation</h1>"
        "<p>A self-hosted, open-source Laravel Cloud built on Kubernetes: environments, "
        "previews, managed resources, scale-to-zero, a CLI/API, and an agent-first MCP interface.</p>"
        '<div class="cards">{cards}</div>'
        "<h2>Documentation</h2><ul class=\"doc-list\">{docs}</ul>"
        "<h2>Architecture decisions</h2><ul class=\"doc-list\">{adrs}</ul>"
    ).format(
        version=escape(version),
        commit=escape(commit),
        date=escape(date),
        cards="".join(card_html),
        docs=doc_list,
        adrs=adr_list,
    )
    return PAGE_TEMPLATE.format(
        title="Documentation",
        css=CSS,
        version=escape(version),
        commit=escape(commit),
        date=escape(date),
        nav=nav,
        main_class="home",
        content=content,
        home_href="index.html",
        changelog_href="changelog.html",
        versions_href="../index.html",
    )


def render_versions_index(versions: list[dict]) -> str:
    rows = []
    for entry in versions:
        rows.append(
            '<li><a href="{path}index.html">v{version}</a> — {date} · {pages} pages '
            '· <a href="{path}changelog.html">changelog</a></li>'.format(
                path=escape(entry["path"]),
                version=escape(entry["version"]),
                date=escape(entry.get("date", "unknown")),
                pages=entry.get("pages", 0),
            )
        )
    return (
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">"
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        "<title>Stratus documentation versions</title><style>{css}</style></head>"
        '<body><main class="home"><h1>Stratus documentation</h1>'
        "<p>Versioned documentation sites built from each release.</p>"
        "<ul>{rows}</ul></main></body></html>\n"
    ).format(css=CSS, rows="".join(rows))


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_versions(output: pathlib.Path, entry: dict) -> list[dict]:
    versions_path = output / "versions.json"
    existing: list[dict] = []
    if versions_path.is_file():
        try:
            data = json.loads(versions_path.read_text())
            existing = [item for item in data.get("versions", []) if isinstance(item, dict)]
        except (ValueError, OSError):
            existing = []
    merged = [item for item in existing if item.get("version") != entry["version"]]
    merged.append(entry)

    def sort_key(item: dict) -> tuple:
        parts = re.split(r"[.\-+]", str(item.get("version", "0")))
        return tuple((0, int(part)) if part.isdigit() else (1, part) for part in parts)

    merged.sort(key=sort_key, reverse=True)
    document = {"schema": 1, "latest": merged[0]["version"], "versions": merged}
    versions_path.write_text(json.dumps(document, indent=2) + "\n")
    (output / "index.html").write_text(render_versions_index(merged))
    return merged


def build_site(
    root: pathlib.Path,
    docs_dir: pathlib.Path,
    version: str,
    commit: str,
    date: str,
    output: pathlib.Path,
    archive: pathlib.Path | None,
) -> dict:
    sources = collect_sources(root, docs_dir)
    if not sources:
        raise SystemExit("no documentation pages found under {}".format(docs_dir))
    page_map = {entry["rel"]: entry["out"] for entry in sources}
    titles: dict[str, str] = {}
    contents: dict[str, str] = {}
    for entry in sources:
        markdown = entry["path"].read_text(encoding="utf-8")
        contents[entry["rel"]] = markdown
        titles[entry["rel"]] = page_title(markdown, entry["path"].stem)

    version_dir = output / version
    if version_dir.exists():
        shutil.rmtree(version_dir)
    (version_dir / "adr").mkdir(parents=True, exist_ok=True)

    missing: list[tuple[str, str]] = []
    ids_by_page: dict[str, set[str]] = {}
    files: dict[str, str] = {}
    for entry in sources:
        markdown = contents[entry["rel"]]
        converter = Converter(root, page_map, entry["out"], entry["rel"])
        body = converter.render(markdown)
        missing.extend(converter.missing)
        ids_by_page[entry["out"]] = converter.used_ids
        banner = ""
        if entry["out"] == "changelog.html":
            notes_link = ""
            for candidate in page_map:
                if candidate.endswith("18-release-notes.md"):
                    notes_link = ' · <a href="{}">release notes</a>'.format(
                        escape(href_from(entry["out"], page_map[candidate]))
                    )
                    break
            banner = (
                '<div class="banner"><strong>Release v{}</strong> · per-release changelog generated '
                "from the git history at {} ({}){}</div>"
            ).format(escape(version), escape(date), escape(commit[:12]), notes_link)
        nav = build_nav(sources, titles, entry["out"])
        page = PAGE_TEMPLATE.format(
            title=escape(titles[entry["rel"]]),
            css=CSS,
            version=escape(version),
            commit=escape(commit),
            date=escape(date),
            nav=nav,
            main_class="",
            content="{}{}".format(banner, "<article>{}</article>".format(body)),
            home_href=escape(href_from(entry["out"], "index.html")),
            changelog_href=escape(href_from(entry["out"], "changelog.html")),
            versions_href=escape(href_from(entry["out"], "../index.html")),
        )
        target = version_dir / entry["out"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(page)
        files[entry["out"]] = sha256_bytes(page.encode("utf-8"))

    home_nav = build_nav(sources, titles, "index.html")
    home = render_home(version, commit, date, sources, titles, home_nav)
    (version_dir / "index.html").write_text(home)
    files["index.html"] = sha256_bytes(home.encode("utf-8"))

    manifest = {
        "schema": 1,
        "version": version,
        "commit": commit,
        "date": date,
        "source": "docs",
        "pages": len(sources),
        "files": files,
        "missing_links": missing,
    }
    manifest_text = json.dumps(manifest, indent=2, sort_keys=True) + "\n"
    (version_dir / "site-manifest.json").write_text(manifest_text)

    entry = {
        "version": version,
        "path": version + "/",
        "commit": commit,
        "date": date,
        "pages": len(sources),
        "changelog": version + "/changelog.html",
        "manifest": version + "/site-manifest.json",
    }
    versions = write_versions(output, entry)
    if archive is not None:
        write_archive(output, version, archive)
    return {"sources": sources, "missing": missing, "ids": ids_by_page, "versions": versions, "files": files}


def write_archive(output: pathlib.Path, version: str, archive: pathlib.Path) -> None:
    archive.parent.mkdir(parents=True, exist_ok=True)
    members: list[tuple[str, pathlib.Path]] = []
    for name in ("index.html", "versions.json"):
        path = output / name
        if path.is_file():
            members.append((name, path))
    for path in sorted((output / version).rglob("*")):
        if path.is_file():
            members.append((path.relative_to(output).as_posix(), path))
    members.sort(key=lambda item: item[0])
    with archive.open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, compresslevel=9, mtime=0) as gz:
            with tarfile.open(fileobj=gz, mode="w") as tar:
                for name, path in members:
                    info = tarfile.TarInfo(name)
                    data = path.read_bytes()
                    info.size = len(data)
                    info.mode = 0o644
                    info.mtime = 0
                    info.uid = 0
                    info.gid = 0
                    info.uname = ""
                    info.gname = ""
                    tar.addfile(info, io.BytesIO(data))


def html_links(page: str, markup: str) -> list[str]:
    return re.findall(r'href="([^"]+)"', markup)


def check_links(
    output_root: pathlib.Path,
    version: str,
    ids_by_page: dict[str, set[str]],
    missing: list[tuple[str, str]],
) -> list[str]:
    errors: list[str] = []
    version_dir = output_root / version
    for source, url in missing:
        errors.append("{}: unresolved documentation link {}".format(source, url))
    pages = sorted(version_dir.rglob("*.html"))
    for page_path in pages:
        rel = page_path.relative_to(version_dir).as_posix()
        markup = page_path.read_text()
        for raw_href in html_links(rel, markup):
            href = html.unescape(raw_href)
            if href.startswith(("http://", "https://", "mailto:", "//")):
                continue
            path_part, _, anchor = href.partition("#")
            if not path_part:
                target_rel = rel
                target_path = page_path
            else:
                target_rel = posixpath.normpath(
                    posixpath.join(version, posixpath.dirname(rel), path_part)
                )
                if target_rel.startswith("../") or target_rel.startswith("/"):
                    errors.append("{}: link leaves the site: {}".format(rel, href))
                    continue
                target_path = output_root / target_rel
                if not target_path.exists():
                    errors.append("{}: broken link: {}".format(rel, href))
                    continue
            if anchor and target_rel.startswith(version + "/"):
                page_key = target_rel[len(version) + 1:]
                if page_key in ids_by_page and anchor not in ids_by_page[page_key]:
                    errors.append("{}: broken anchor: {}".format(rel, href))
    return errors


def tree_digest(directory: pathlib.Path) -> dict[str, str]:
    digest: dict[str, str] = {}
    for path in sorted(directory.rglob("*")):
        if path.is_file():
            digest[path.relative_to(directory).as_posix()] = sha256_bytes(path.read_bytes())
    return digest


def run_check(root: pathlib.Path, docs_dir: pathlib.Path, version: str, commit: str, date: str) -> int:
    with tempfile.TemporaryDirectory() as raw:
        base = pathlib.Path(raw)
        first = base / "one"
        second = base / "two"
        result = build_site(root, docs_dir, version, commit, date, first, base / "one-docs.tar.gz")
        build_site(root, docs_dir, version, commit, date, second, base / "two-docs.tar.gz")
        errors = check_links(first, version, result["ids"], result["missing"])
        if tree_digest(first) != tree_digest(second):
            errors.append("site output is not deterministic between builds")
        archive_one = (base / "one-docs.tar.gz").read_bytes()
        archive_two = (base / "two-docs.tar.gz").read_bytes()
        if archive_one != archive_two:
            errors.append("docs archive is not deterministic between builds")
        manifest = json.loads((first / version / "site-manifest.json").read_text())
        if manifest.get("pages") != len(result["sources"]):
            errors.append("manifest page count mismatch")
        changelog = (first / version / "changelog.html").read_text()
        if "Release v{}".format(version) not in changelog or "Changelog" not in changelog:
            errors.append("per-release changelog page is missing the release heading")
        if any(entry["rel"].endswith("18-release-notes.md") for entry in result["sources"]):
            if not (first / version / "18-release-notes.html").is_file():
                errors.append("release notes page was not generated")
        versions = json.loads((first / "versions.json").read_text())
        if versions.get("latest") != version:
            errors.append("versions.json does not list the built version as latest")
        if errors:
            for error in errors:
                print("error: {}".format(error), file=sys.stderr)
            return 1
        print(
            "docs site check: {} pages, {} links verified, {} archive bytes, deterministic".format(
                len(result["sources"]),
                sum(1 for _ in (first / version).rglob("*.html")),
                len(archive_one),
            )
        )
        return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("--docs", default="", help="docs directory (defaults to <root>/docs)")
    parser.add_argument("--version", default="", help="release version (defaults to the Helm chart version)")
    parser.add_argument("--output", default="dist/docs", help="output directory for versioned sites")
    parser.add_argument("--archive", default="", help="optional reproducible tarball path")
    parser.add_argument("--commit", default=None)
    parser.add_argument("--date", default=None)
    parser.add_argument("--check", action="store_true", help="build twice and validate links/determinism")
    arguments = parser.parse_args()

    root = pathlib.Path(arguments.root).resolve()
    docs_dir = pathlib.Path(arguments.docs).resolve() if arguments.docs else root / "docs"
    version = arguments.version
    if not version:
        chart = root / "deploy" / "helm" / "stratus" / "Chart.yaml"
        match = re.search(r"^version:\s*([^\s#]+)", chart.read_text(), re.M) if chart.is_file() else None
        version = match.group(1).strip("\"'") if match else "0.0.0"
    version = version.lstrip("v")
    commit, date = git_meta(root, arguments.commit, arguments.date)
    if arguments.check:
        return run_check(root, docs_dir, version, commit, date)

    output = pathlib.Path(arguments.output)
    if not output.is_absolute():
        output = pathlib.Path.cwd() / output
    output.mkdir(parents=True, exist_ok=True)
    archive = None
    if arguments.archive:
        archive = pathlib.Path(arguments.archive)
        if not archive.is_absolute():
            archive = pathlib.Path.cwd() / archive
    result = build_site(root, docs_dir, version, commit, date, output, archive)
    if result["missing"]:
        for source, url in result["missing"]:
            print("error: {}: unresolved documentation link {}".format(source, url), file=sys.stderr)
        return 1
    print(
        "docs site: v{} at {} ({} pages, {} files)".format(
            version, output / version, len(result["sources"]), len(result["files"])
        )
    )
    if archive is not None:
        print("docs archive: {} ({} bytes)".format(archive, archive.stat().st_size))
    print("versions: {}".format(", ".join(item["version"] for item in result["versions"])))
    return 0


if __name__ == "__main__":
    sys.exit(main())
