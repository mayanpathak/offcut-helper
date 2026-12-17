#!/usr/bin/env bash
# Assembles the folder the installer packs (plan H12):
#
#   <out>/Offcut Helper/
#     offcut-helper.exe
#     tools/yt-dlp.exe  tools/deno.exe  tools/ffmpeg.exe
#     licenses/THIRD_PARTY_LICENSES.txt  and each program's own texts
#   <out>/bundle.txt     every file with its size and SHA-256
#
# The three tools are taken from a folder outside the repo and must match
# bundle/tools.lock byte for byte, so a release can only hold the files that
# were checked. Run in Git Bash, from the repo:
#
#   tools/make-bundle.sh <out> [<tools folder>]
#
# The tools folder defaults to C:/Users/Mayan/offcut-helper-kit/bundle-tools
# and holds yt-dlp.exe, deno.exe, ffmpeg.exe and ffmpeg-build.txt.
# It prints the helper's version on its last line.
set -euo pipefail

out="${1:?the output folder}"
tools_dir="${2:-C:/Users/Mayan/offcut-helper-kit/bundle-tools}"
repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-C:/Users/Mayan/offcut-helper-kit/target}"
export CARGO_INCREMENTAL=0
python="${PYTHON:-python}"

lock() { # the value of a key in bundle/tools.lock
  local v
  v="$(grep -m1 "^$1 " bundle/tools.lock | cut -d' ' -f2- | tr -d '\r')"
  [ -n "$v" ] || { echo "make-bundle: bundle/tools.lock has no $1" >&2; exit 1; }
  printf '%s' "$v"
}
sha() { sha256sum "$1" | cut -d' ' -f1; }

for tool in ytdlp:yt-dlp.exe deno:deno.exe ffmpeg:ffmpeg.exe; do
  key="${tool%%:*}"; file="${tool##*:}"
  [ -f "$tools_dir/$file" ] || { echo "make-bundle: $tools_dir/$file is missing" >&2; exit 1; }
  want="$(lock "${key}_sha256")"; got="$(sha "$tools_dir/$file")"
  [ "$want" = "$got" ] || { echo "make-bundle: $file is $got, the lock says $want" >&2; exit 1; }
done

# HELPER_FEATURES=fake builds a test-only helper that accepts `--fake`
# (contract §11); tools/make-setup.sh marks such a setup file in its name.
cargo build --release --offline --locked -p helper-app ${HELPER_FEATURES:+--features "$HELPER_FEATURES"}
helper_version="$(cargo metadata --format-version 1 --offline --no-deps \
  | "$python" -I -c "import json,sys; print(next(p['version'] for p in json.load(sys.stdin)['packages'] if p['name']=='helper-app'))" | tr -d '\r')"

dest="$out/Offcut Helper"
rm -rf "$dest"
mkdir -p "$dest/tools" "$dest/licenses/yt-dlp" "$dest/licenses/ffmpeg" "$dest/licenses/deno" "$dest/licenses/helper"

cp "$CARGO_TARGET_DIR/release/offcut-helper.exe" "$dest/offcut-helper.exe"
cp "$tools_dir/yt-dlp.exe" "$tools_dir/deno.exe" "$tools_dir/ffmpeg.exe" "$dest/tools/"

cp licenses/yt-dlp/LICENSE.txt licenses/yt-dlp/GPL-3.0.txt licenses/yt-dlp/THIRD_PARTY_LICENSES.txt "$dest/licenses/yt-dlp/"
cp licenses/ffmpeg/COPYING.LGPLv2.1.txt licenses/ffmpeg/mingw-w64-runtime.txt "$dest/licenses/ffmpeg/"
cp "$tools_dir/ffmpeg-build.txt" "$dest/licenses/ffmpeg/ffmpeg-build.txt"
cp tools/build-ffmpeg.sh "$dest/licenses/ffmpeg/build-ffmpeg.sh"
cp licenses/deno/LICENSE.md licenses/deno/v8-LICENSE.txt licenses/deno/crates.txt "$dest/licenses/deno/"

# The build record must be the one of the very file being shipped.
grep -q "ffmpeg.exe sha256: $(lock ffmpeg_sha256)" "$dest/licenses/ffmpeg/ffmpeg-build.txt" \
  || { echo "make-bundle: ffmpeg-build.txt is not this ffmpeg.exe's record" >&2; exit 1; }
grep -q "^The Rust libraries built into deno.exe $(lock deno_version)$" licenses/deno/crates.txt \
  || { echo "make-bundle: licenses/deno/crates.txt is not for Deno $(lock deno_version)" >&2; exit 1; }

cargo metadata --format-version 1 --offline --filter-platform x86_64-pc-windows-msvc \
  | "$python" -I tools/helper-crates.py "$dest/licenses/helper/crates.txt"

sed -e "s|{{HELPER_VERSION}}|$helper_version|g" \
    -e "s|{{YTDLP_VERSION}}|$(lock ytdlp_version)|g" \
    -e "s|{{YTDLP_SOURCE}}|$(lock ytdlp_source)|g" \
    -e "s|{{YTDLP_SHA256}}|$(lock ytdlp_sha256)|g" \
    -e "s|{{FFMPEG_VERSION}}|$(lock ffmpeg_version)|g" \
    -e "s|{{FFMPEG_SOURCE}}|$(lock ffmpeg_source)|g" \
    -e "s|{{FFMPEG_SOURCE_SHA256}}|$(lock ffmpeg_source_sha256)|g" \
    -e "s|{{DENO_VERSION}}|$(lock deno_version)|g" \
    -e "s|{{DENO_SOURCE}}|$(lock deno_source)|g" \
    -e "s|{{DENO_ZIP_SHA256}}|$(lock deno_zip_sha256)|g" \
    licenses/NOTICES.template.txt > "$dest/licenses/THIRD_PARTY_LICENSES.txt"
if grep -q "{{" "$dest/licenses/THIRD_PARTY_LICENSES.txt"; then
  echo "make-bundle: a placeholder is left in the notices" >&2; exit 1
fi

{
  echo "Offcut Helper $helper_version"
  ( cd "$dest" && find . -type f | sort | while read -r f; do
      printf '%s %12s  %s\n' "$(sha "$f")" "$(stat -c %s "$f")" "${f#./}"
    done )
} > "$out/bundle.txt"
total="$(du -sm "$dest" | cut -f1)"
echo "make-bundle: $dest ($total MB)"
echo "$helper_version"
