#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

NAME="cosmic-hugo"
APPID="io.github.devlinb.CosmicHugo"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
ARCH="$(dpkg --print-architecture)"
BINARY="target/release/${NAME}"

if [[ ! -x "$BINARY" ]]; then
    echo "Release binary not found at $BINARY. Run 'cargo +1.95.0 build --locked --release' first." >&2
    exit 1
fi

STAGE_DIR="$(mktemp -d)"
chmod 0755 "$STAGE_DIR"
trap 'rm -rf "$STAGE_DIR"' EXIT

install -Dm0755 "$BINARY" "$STAGE_DIR/usr/bin/$NAME"
install -Dm0644 "resources/app.desktop" "$STAGE_DIR/usr/share/applications/${APPID}.desktop"
install -Dm0644 "resources/app.metainfo.xml" "$STAGE_DIR/usr/share/metainfo/${APPID}.metainfo.xml"
install -Dm0644 "resources/icons/hicolor/scalable/apps/icon.svg" "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps/${APPID}.svg"
install -Dm0644 "LICENSE" "$STAGE_DIR/usr/share/doc/${NAME}/LICENSE"

mkdir -p "$STAGE_DIR/DEBIAN"
chmod 0755 "$STAGE_DIR/DEBIAN"
cat > "$STAGE_DIR/DEBIAN/control" <<EOF
Package: ${NAME}
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: ${ARCH}
Maintainer: Devlin <devlinb@users.noreply.github.com>
Recommends: hugo, git
Description: Native COSMIC desktop Markdown editor for Hugo blogs
 Edit existing Hugo blog repositories in place with post search and filtering,
 Hugo post creation, browser preview, and configurable publishing workflows.
 Derived from Cedilla (GPL-3.0).
EOF
chmod 0644 "$STAGE_DIR/DEBIAN/control"

mkdir -p dist
OUT="dist/${NAME}_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$STAGE_DIR" "$OUT"
echo "Built $OUT"
