#!/usr/bin/env bash
# Copy the licences and notices of what is built into the programs: collect-licenses.sh DEST
# installer/nghien.iss lists the same files for Windows.
set -euo pipefail
dest=$1
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$dest"
# The vendored GridCraft engine. It is built without its optional fonts.
cp "$root"/vendor/gridcraft/{LICENSE-MIT,LICENSE-APACHE,NOTICE,ATTRIBUTION.md} "$dest/"
# The interface icons (gpui-kit-assets).
cp "$root/packaging/LICENSE-LUCIDE.txt" "$dest/"
