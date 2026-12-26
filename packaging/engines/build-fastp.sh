#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Build fastp (MIT) from official source tarball into $1.
#   Linux (Alpine/musl) → fully static binary
#   Windows (MSYS2 MINGW64) → statically linked fastp.exe
# Usage: build-fastp.sh <out-dir> [work-dir]
set -euo pipefail

FASTP_VERSION=1.4.0
FASTP_SHA256=28c0537e9d1f32f5a5c404562e6a282bf373b034a4c3a3610d9aa31d6429b550
OUT="$(mkdir -p "$1" && cd "$1" && pwd)"
WORK="$(mktemp -d "${2:-${TMPDIR:-/tmp}}/fastp.XXXXXXXX")"
cd "$WORK"

TARBALL="fastp-${FASTP_VERSION}.tar.gz"
URL="https://github.com/OpenGene/fastp/archive/refs/tags/v${FASTP_VERSION}.tar.gz"
[ -f "$TARBALL" ] || curl -fsSL --retry 4 -o "$TARBALL" "$URL"
echo "$FASTP_SHA256  $TARBALL" | sha256sum -c -
tar xzf "$TARBALL"
cd "fastp-${FASTP_VERSION}"

EXE=""
LDFLAGS="-static"
case "$(uname -s)" in
  MINGW*|MSYS*) EXE=".exe" ;;
esac

JOBS="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)"
make -j"$JOBS" LDFLAGS="$LDFLAGS"
install -m 755 "fastp${EXE}" "$OUT/fastp${EXE}"
strip "$OUT/fastp${EXE}" 2>/dev/null || true
mkdir -p "$OUT/licenses"
cp LICENSE "$OUT/licenses/fastp-LICENSE.txt"
"$OUT/fastp${EXE}" --version
echo "fastp installed to $OUT"
