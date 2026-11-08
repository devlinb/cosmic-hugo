#!/usr/bin/env bash
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
site=$(mktemp -d "$repo_root/.hugo smoke.XXXXXX")
trap 'rm -rf -- "$site"' EXIT

if ! command -v hugo >/dev/null 2>&1; then
    echo "hugo executable not found on PATH" >&2
    exit 1
fi

mkdir -p "$site/archetypes" "$site/layouts/_default" "$site/content/posts"
cat > "$site/hugo.toml" <<'TOML'
baseURL = "https://example.org/"
title = "COSMIC Hugo smoke site"
languageCode = "en-us"
TOML

cat > "$site/archetypes/default.md" <<'ARCHETYPE'
+++
date = '{{ .Date }}'
draft = true
title = 'Synthetic Smoke Post'
+++
ARCHETYPE

cat > "$site/layouts/_default/single.html" <<'HTML'
<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>{{ .Title }}</title></head>
<body><main>{{ .Content }}</main></body>
</html>
HTML

# Exercise the same content-creation command the app invokes, from a site root
# whose name contains spaces.
(cd -- "$site" && hugo new content posts/test-post/index.md)

python3 - "$site/content/posts/test-post/index.md" <<'PY'
import pathlib
import sys
import tomllib

post = pathlib.Path(sys.argv[1])
source = post.read_text(encoding="utf-8")
if not source.startswith("+++\n"):
    raise SystemExit("generated post did not use TOML front matter")
_, front_matter, _body = source.split("+++", 2)
metadata = tomllib.loads(front_matter)
assert metadata.get("title") == "Synthetic Smoke Post", metadata
assert metadata.get("date"), metadata
assert metadata.get("draft") is True, metadata

with post.open("a", encoding="utf-8") as stream:
    stream.write(
        "\nA synthetic café paragraph with Unicode: naïve, 東京, and ✨. "
        "It references a note[^note].\n\n"
        "[^note]: Première paragraph of the synthetic footnote.\n\n"
        "    Deuxième paragraph keeps the source multi-paragraph.\n"
    )
PY

(cd -- "$site" && hugo list all > "$site/list-all.csv")
python3 - "$site/list-all.csv" <<'PY'
import csv
import pathlib
import sys

with pathlib.Path(sys.argv[1]).open(newline="", encoding="utf-8") as stream:
    rows = csv.DictReader(stream)
    required = {"path", "title", "draft"}
    if rows.fieldnames is None or not required.issubset(rows.fieldnames):
        raise SystemExit(f"unexpected `hugo list all` CSV header: {rows.fieldnames!r}")
    matching = [
        row
        for row in rows
        if "test-post" in (row.get("path") or "").replace("\\", "/")
    ]

if len(matching) != 1:
    raise SystemExit(f"expected one test-post row in `hugo list all`, got {matching!r}")
row = matching[0]
if row["title"] != "Synthetic Smoke Post":
    raise SystemExit(f"unexpected CSV title: {row['title']!r}")
if row["draft"].strip().lower() not in {"true", "1"}:
    raise SystemExit(f"draft post missing or not marked draft in CSV: {row!r}")
if not (row.get("date") or "").strip():
    raise SystemExit(f"date missing from `hugo list all` CSV: {row!r}")
PY

(cd -- "$site" && hugo --buildDrafts)
python3 - "$site/public/posts/test-post/index.html" <<'PY'
import pathlib
import sys

html = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
for expected in (
    "A synthetic café paragraph",
    "Première paragraph of the synthetic footnote.",
    "Deuxième paragraph keeps the source multi-paragraph.",
):
    if expected not in html:
        raise SystemExit(f"built HTML is missing expected content: {expected!r}")
if "footnote" not in html.lower():
    raise SystemExit("built HTML does not contain rendered footnote markup")
PY

echo "Hugo CLI smoke check passed."
