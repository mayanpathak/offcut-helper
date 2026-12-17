#!/usr/bin/env bash
# Builds what the rehearsal needs and runs it (plan H16; the story itself is
# in tools/rehearse-release.py). Run in Git Bash, from the repo:
#
#   tools/rehearse-release.sh
#
# It builds a developer's helper twice: once as the source stands, and once
# from a copy of the same source with the next version number, so there is a
# real "newer version" to update to. Nothing is installed, nothing is
# uploaded, the founder's key is not used, no YouTube call is made.
#
# KIT (default C:/Users/Mayan/offcut-helper-kit) holds the work folder
# (KIT/rehearsal) and the three real tools (KIT/bundle-tools). If
# KIT/rehearsal/yt-dlp-older/<version>/ holds an older official yt-dlp
# release (SHA2-256SUMS, SHA2-256SUMS.sig, yt-dlp.exe), the pin is rehearsed
# too. PYTHON names the Python to use.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
kit="${KIT:-C:/Users/Mayan/offcut-helper-kit}"
python="${PYTHON:-python}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$kit/target}"
export CARGO_INCREMENTAL=0
work="$kit/rehearsal"
cd "$repo"

version="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
next="${version%.*}.$(( ${version##*.} + 1 ))"
echo "rehearse: helper $version, and the same source as $next"

rm -rf "$work/src" "$work/old" "$work/new"
mkdir -p "$work/src" "$work/old" "$work/new"
# The source as it stands (tracked and new files; nothing ignored).
git ls-files -co --exclude-standard -z | xargs -0 cp --parents -t "$work/src"
sed -i "0,/^version = \"$version\"/s//version = \"$next\"/" "$work/src/Cargo.toml"
grep -q "^version = \"$next\"" "$work/src/Cargo.toml" || { echo "rehearse: the version was not changed" >&2; exit 1; }

# The newer one first: both builds leave their program at the same place.
( cd "$work/src" && cargo build --offline -p helper-app 2>&1 | tail -1 )
cp "$CARGO_TARGET_DIR/debug/offcut-helper.exe" "$work/new/offcut-helper.exe"
cargo build --offline --locked -p helper-app -p release-tool 2>&1 | tail -1
cp "$CARGO_TARGET_DIR/debug/offcut-helper.exe" "$work/old/offcut-helper.exe"
rm -rf "$work/src"

older=()
[ ! -d "$work/yt-dlp-older" ] || older=("$(cygpath -m "$work/yt-dlp-older")")
"$python" -I tools/rehearse-release.py \
  "$(cygpath -m "$work/old/offcut-helper.exe")" "$(cygpath -m "$work/new/offcut-helper.exe")" \
  "$(cygpath -m "$CARGO_TARGET_DIR/debug/offcut-release.exe")" "$(cygpath -m "$kit/bundle-tools")" "${older[@]}"
