#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Download the pinned aria2c for a platform and verify its SHA-256.
# Usage: fetch-aria2.sh <windows-x64|linux-x86_64|linux-aarch64> <out-dir>
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
source "$HERE/versions.env"
PLATFORM="$1"
OUT="$(mkdir -p "$2" && cd "$2" && pwd)"
case "$PLATFORM" in
  windows-x64) URL="$ARIA2_WIN64_URL"; SHA="$ARIA2_WIN64_SHA256" ;;
  linux-x86_64) URL="$ARIA2_LINUX_X86_64_URL"; SHA="$ARIA2_LINUX_X86_64_SHA256" ;;
  linux-aarch64) URL="$ARIA2_LINUX_AARCH64_URL"; SHA="$ARIA2_LINUX_AARCH64_SHA256" ;;
  *) echo "unknown platform $PLATFORM" >&2; exit 2 ;;
esac
# Static Linux ZIPs contain only aria2c. Always use the matching upstream
# license, checked before any network request or engine installation.
COPYING="$HERE/aria2-COPYING.txt"
echo "$ARIA2_COPYING_SHA256  $COPYING" | sha256sum -c -
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
curl -fsSL --retry 4 -o "$TMP/aria2.zip" "$URL"
echo "$SHA  $TMP/aria2.zip" | sha256sum -c -
( cd "$TMP" && unzip -q aria2.zip )
BIN="$(find "$TMP" -type f \( -name aria2c -o -name aria2c.exe \) | head -1)"
mkdir -p "$OUT/licenses"
if [ "$PLATFORM" = windows-x64 ]; then
  # Preserve the exception notice distributed in the pinned Windows ZIP.
  WIN_DIR="$(dirname "$BIN")"
  echo "$ARIA2_COPYING_SHA256  $WIN_DIR/COPYING" | sha256sum -c -
  install -m 644 "$WIN_DIR/LICENSE.OpenSSL" "$OUT/licenses/aria2-LICENSE.OpenSSL.txt"
fi
install -m 644 "$COPYING" "$OUT/licenses/aria2-COPYING.txt"
install -m 755 "$BIN" "$OUT/$(basename "$BIN")"
echo "aria2c ${ARIA2_VERSION} ($PLATFORM) installed to $OUT"
