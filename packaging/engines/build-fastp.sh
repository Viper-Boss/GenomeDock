#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Build fastp (MIT) from official source tarball into $1.
#   Linux (Alpine/musl) → fully static binary
#   Windows (MSYS2 MINGW64) → statically linked fastp.exe
# Usage: build-fastp.sh <out-dir> [work-dir]
set -euo pipefail

FASTP_VERSION="${FASTP_VERSION:-1.4.0}"
OUT="$(mkdir -p "$1" && cd "$1" && pwd)"
WORK="${2:-$(mktemp -d)}"
mkdir -p "$WORK"
cd "$WORK"

TARBALL="fastp-${FASTP_VERSION}.tar.gz"
URL="https://github.com/OpenGene/fastp/archive/refs/tags/v${FASTP_VERSION}.tar.gz"
[ -f "$TARBALL" ] || curl -fsSL --retry 4 -o "$TARBALL" "$URL"
if [ -n "${FASTP_SHA256:-}" ]; then
  echo "${FASTP_SHA256}  ${TARBALL}" | sha256sum -c -
fi

rm -rf "fastp-${FASTP_VERSION}"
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
