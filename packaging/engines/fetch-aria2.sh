#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Download the pinned aria2c for a platform and verify its SHA-256.
# Usage: fetch-aria2.sh <windows-x64|linux-x86_64|linux-aarch64> <out-dir>
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
source "$HERE/versions.env"
PLATFORM="$1"
OUT="$(mkdir -p "$2" && cd "$2" && pwd)"
TMP="$(mktemp -d)"
case "$PLATFORM" in
  windows-x64) URL="$ARIA2_WIN64_URL"; SHA="$ARIA2_WIN64_SHA256" ;;
  linux-x86_64) URL="$ARIA2_LINUX_X86_64_URL"; SHA="$ARIA2_LINUX_X86_64_SHA256" ;;
  linux-aarch64) URL="$ARIA2_LINUX_AARCH64_URL"; SHA="$ARIA2_LINUX_AARCH64_SHA256" ;;
  *) echo "unknown platform $PLATFORM" >&2; exit 2 ;;
esac
curl -fsSL --retry 4 -o "$TMP/aria2.zip" "$URL"
echo "$SHA  $TMP/aria2.zip" | sha256sum -c -
( cd "$TMP" && unzip -q aria2.zip )
BIN="$(find "$TMP" -type f \( -name aria2c -o -name aria2c.exe \) | head -1)"
install -m 755 "$BIN" "$OUT/$(basename "$BIN")"
mkdir -p "$OUT/licenses"
COPYING="$(find "$TMP" -name COPYING | head -1 || true)"
if [ -n "$COPYING" ]; then cp "$COPYING" "$OUT/licenses/aria2-COPYING.txt"; fi
echo "aria2c ${ARIA2_VERSION} ($PLATFORM) installed to $OUT"
