#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Assemble a fnOS application package (.fpk).
#
#   build-fpk.sh --arch x86|arm --server <genomedock-server binary> \
#                --engines <dir with minimap2 samtools bgzip tabix aria2c> \
#                --version 0.1.0 --out <output dir>
#
# If the official `fnpack` tool is on PATH it is used to build the package
# (recommended). Otherwise the same layout is packed with tar: app files go
# into app.tgz next to manifest, cmd/, config/, wizard/ and the icons.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
ARCH="" SERVER="" ENGINES="" VERSION="" OUT="$ROOT/dist-packages"
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --server) SERVER="$2"; shift 2 ;;
    --engines) ENGINES="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
SERVER="$(realpath "$SERVER")"; ENGINES="$(realpath "$ENGINES")"
[ -n "$ARCH" ] && [ -f "$SERVER" ] && [ -d "$ENGINES" ] && [ -n "$VERSION" ] || { echo "missing arguments" >&2; exit 2; }
case "$ARCH" in x86) ELF="x86-64" ;; arm) ELF="aarch64" ;; *) echo "arch must be x86 or arm" >&2; exit 2 ;; esac

# Refuse to package binaries for the wrong CPU or dynamically linked ones.
for b in "$SERVER" "$ENGINES/minimap2" "$ENGINES/bcftools" "$ENGINES/samtools" "$ENGINES/bgzip" "$ENGINES/tabix" "$ENGINES/aria2c"; do
  [ -f "$b" ] || { echo "missing $b" >&2; exit 1; }
  info="$(file -b "$b")"
  case "$info" in *"$ELF"*) ;; *) echo "$b is not a $ELF binary: $info" >&2; exit 1 ;; esac
  case "$info" in *"statically linked"*|*"static-pie linked"*) ;; *) echo "warning: $b is not statically linked: $info" >&2 ;; esac
done

STAGE="$(mktemp -d)/genomedock"
mkdir -p "$STAGE/app/bin" "$STAGE/app/engines/licenses" "$STAGE/app/ui/images"
sed -e "s/@VERSION@/$VERSION/" -e "s/@PLATFORM@/$ARCH/" "$HERE/manifest.in" > "$STAGE/manifest"
cp -r "$HERE/cmd" "$HERE/config" "$HERE/wizard" "$STAGE/"
chmod 755 "$STAGE"/cmd/*
cp "$HERE/ui/images/icon_64.png" "$STAGE/ICON.PNG"
cp "$HERE/ui/images/icon_256.png" "$STAGE/ICON_256.PNG"
install -m 755 "$SERVER" "$STAGE/app/bin/genomedock-server"
for e in minimap2 bcftools samtools bgzip tabix aria2c; do install -m 755 "$ENGINES/$e" "$STAGE/app/engines/$e"; done
for name in bcftools-LICENSE htslib-LICENSE minimap2-LICENSE samtools-LICENSE aria2-COPYING; do
  test -s "$ENGINES/licenses/$name.txt" || { echo "Missing license: $name.txt" >&2; exit 1; }
done
cmp "$ROOT/packaging/engines/aria2-COPYING.txt" "$ENGINES/licenses/aria2-COPYING.txt"
cp -r "$ENGINES/licenses/." "$STAGE/app/engines/licenses/"
cp "$HERE/ui/config" "$STAGE/app/ui/config"
cp "$HERE/ui/images/"*.png "$STAGE/app/ui/images/"
cp "$ROOT/LICENSE" "$STAGE/app/LICENSE"
cp "$ROOT/THIRD_PARTY_NOTICES.md" "$STAGE/app/THIRD_PARTY_NOTICES.md"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
NAME="genomedock_${VERSION}_${ARCH}.fpk"
if command -v fnpack >/dev/null 2>&1; then
  ( cd "$STAGE" && fnpack build )
  mv "$STAGE"/*.fpk "$OUT/$NAME"
else
  ( cd "$STAGE/app" && tar --owner=0 --group=0 -czf ../app.tgz . )
  rm -rf "$STAGE/app"
  ( cd "$STAGE" && tar --owner=0 --group=0 -czf "$OUT/$NAME" manifest cmd config wizard ICON.PNG ICON_256.PNG app.tgz )
fi
( cd "$OUT" && sha256sum "$NAME" > "$NAME.sha256" )
echo "built $OUT/$NAME"
