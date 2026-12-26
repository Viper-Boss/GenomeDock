#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Build pinned, checksum-verified minimap2 + bcftools + samtools + bgzip + tabix into $1.
#   Linux (Alpine/musl) → fully static binaries (used for fnOS and Docker)
#   Windows (MSYS2 MINGW64) → statically linked .exe files
# Usage: build-samtools.sh <out-dir> [work-dir]
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=versions.env
source "$HERE/versions.env"
OUT="$(mkdir -p "$1" && cd "$1" && pwd)"
WORK="${2:-$(mktemp -d)}"
mkdir -p "$WORK"
cd "$WORK"

fetch() { # url sha256
  local f; f="$(basename "$1")"
  [ -f "$f" ] || curl -fsSL --retry 4 -o "$f" "$1"
  echo "$2  $f" | sha256sum -c -
}
fetch "https://github.com/samtools/samtools/releases/download/${SAMTOOLS_VERSION}/samtools-${SAMTOOLS_VERSION}.tar.bz2" "$SAMTOOLS_SHA256"
fetch "https://github.com/samtools/htslib/releases/download/${HTSLIB_VERSION}/htslib-${HTSLIB_VERSION}.tar.bz2" "$HTSLIB_SHA256"
fetch "https://github.com/samtools/bcftools/releases/download/${BCFTOOLS_VERSION}/bcftools-${BCFTOOLS_VERSION}.tar.bz2" "$BCFTOOLS_SHA256"
rm -rf "bcftools-${BCFTOOLS_VERSION}" "samtools-${SAMTOOLS_VERSION}" "htslib-${HTSLIB_VERSION}"
tar xjf "samtools-${SAMTOOLS_VERSION}.tar.bz2"
tar xjf "htslib-${HTSLIB_VERSION}.tar.bz2"
tar xjf "bcftools-${BCFTOOLS_VERSION}.tar.bz2"

EXE=""
case "$(uname -s)" in
  MINGW*|MSYS*)
    EXE=".exe"
    # MinGW has no POSIX <regex.h>; MSYS2's libsystre (TRE) provides it.
    # Static linking needs its dependencies spelled out.
    export LIBS="${LIBS:-} -lsystre -ltre -lintl -liconv"
    export CPPFLAGS="${CPPFLAGS:-} -DLZMA_API_STATIC"
    ;;
esac
# libdeflate speeds up BGZF considerably; use it when a static library exists.
DEFLATE="--with-libdeflate"
if ! ls /usr/lib/libdeflate.a /usr/lib*/libdeflate.a /mingw64/lib/libdeflate.a /usr/lib/x86_64-linux-gnu/libdeflate.a >/dev/null 2>&1; then
  DEFLATE="--without-libdeflate"
fi
HTS_OPTS="--disable-libcurl --disable-gcs --disable-s3 --disable-plugins $DEFLATE"
JOBS="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)"

( cd "htslib-${HTSLIB_VERSION}" && ./configure $HTS_OPTS >/dev/null && make -j"$JOBS" LDFLAGS="-static" bgzip tabix >/dev/null )
( cd "samtools-${SAMTOOLS_VERSION}" && ./configure --without-curses $HTS_OPTS >/dev/null && make -j"$JOBS" LDFLAGS="-static" >/dev/null )

( cd "bcftools-${BCFTOOLS_VERSION}" && ./configure --disable-bcftools-plugins --with-htslib="../htslib-${HTSLIB_VERSION}" $HTS_OPTS >/dev/null && make -j"$JOBS" LDFLAGS="-static" bcftools >/dev/null )

install -m 755 "bcftools-${BCFTOOLS_VERSION}/bcftools${EXE}" "$OUT/bcftools${EXE}"
install -m 755 "samtools-${SAMTOOLS_VERSION}/samtools${EXE}" "$OUT/samtools${EXE}"
install -m 755 "htslib-${HTSLIB_VERSION}/bgzip${EXE}" "$OUT/bgzip${EXE}"
install -m 755 "htslib-${HTSLIB_VERSION}/tabix${EXE}" "$OUT/tabix${EXE}"
strip "$OUT/bcftools${EXE}" "$OUT/samtools${EXE}" "$OUT/bgzip${EXE}" "$OUT/tabix${EXE}" 2>/dev/null || true
mkdir -p "$OUT/licenses"
cp "bcftools-${BCFTOOLS_VERSION}/LICENSE" "$OUT/licenses/bcftools-LICENSE.txt"
cp "samtools-${SAMTOOLS_VERSION}/LICENSE" "$OUT/licenses/samtools-LICENSE.txt"
cp "htslib-${HTSLIB_VERSION}/LICENSE" "$OUT/licenses/htslib-LICENSE.txt"
"$OUT/samtools${EXE}" --version | head -2
"$OUT/bcftools${EXE}" --version | head -2
fetch "https://github.com/lh3/minimap2/releases/download/v${MINIMAP2_VERSION}/minimap2-${MINIMAP2_VERSION}.tar.bz2" "$MINIMAP2_SHA256"
MM_DIR="$(mktemp -d)"
tar xjf "minimap2-${MINIMAP2_VERSION}.tar.bz2" -C "$MM_DIR" --strip-components=1
MM_ARCH=()
case "$(uname -m)" in aarch64|arm64) MM_ARCH+=(aarch64=1) ;; esac
make -C "$MM_DIR" -j"$JOBS" CC=gcc "${MM_ARCH[@]}" LIBS="-static -lm -lz -lpthread"
install -m 755 "$MM_DIR/minimap2${EXE}" "$OUT/minimap2${EXE}"
cp "$MM_DIR/LICENSE.txt" "$OUT/licenses/minimap2-LICENSE.txt"
"$OUT/minimap2${EXE}" --version
echo "genome engines installed to $OUT"
