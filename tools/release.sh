#!/usr/bin/env bash
# A release of Offcut Helper, step by step (plan §3 "Releases are built
# locally by one script from a clean checkout", H16). The steps and what the
# founder does between them: docs/releasing.md. Run in Git Bash.
#
#   tools/release.sh build  <commit> <out>   clean checkout, its own empty build folder, tools
#                                            against the lock, the installer's helper (never the
#                                            test build), the setup, the files under their release
#                                            names, the update list. Stops for the signature.
#   tools/release.sh relist <old out> <out>  a new list for files already released (to
#                                            withdraw a version, or block or pin a yt-dlp)
#   tools/release.sh scan   <out>            Microsoft Defender on every program file
#   tools/release.sh sign   <out>            the founder's signature on the list
#   tools/release.sh plan   <out>            what an upload would send, and where. Sends nothing.
#   tools/release.sh upload <out>            the ONE step that publishes. Files, then the
#                                            signature, then the list; then `public`.
#   tools/release.sh public <out>            downloads everything back over the public
#                                            address and compares it
#
# What the list says, for `build` and `relist` (environment variables):
#   SERIAL          default: one above the last list published and the last one signed
#   MIN_VERSION     the lowest helper version still allowed (default 0.1.0)
#   BLOCKED         withdrawn helper versions, with commas
#   YTDLP_MIN, YTDLP_BLOCKED, YTDLP_PIN     yt-dlp: lowest version, held-back versions, the one to have
#
# Outside the repository (KIT, default C:/Users/Mayan/offcut-helper-kit):
#   KIT/release/signed-serials.txt   every serial the founder's key signed (RECORD names another file)
#   KEY (default C:/Users/Mayan/offcut-helper-keys/manifest-private.txt): opened only by
#   `offcut-release sign`; this script never reads it.
#
# The upload reaches the file host through its S3 interface with four values
# (ASSET_S3_ENDPOINT, ASSET_S3_BUCKET, ASSET_S3_ACCESS_KEY_ID,
# ASSET_S3_SECRET_ACCESS_KEY). They come from the environment, or, when
# HELPER_ENV_FILE names a file of KEY=value lines, from those four lines of
# it. They are never printed, never written, and never on a command line.
set -euo pipefail
set +x

cmd="${1:-}"
repo="$(cd "$(dirname "$0")/.." && pwd)"
kit="${KIT:-C:/Users/Mayan/offcut-helper-kit}"
key="${KEY:-C:/Users/Mayan/offcut-helper-keys/manifest-private.txt}"
record="${RECORD:-$kit/release/signed-serials.txt}"
export CARGO_INCREMENTAL=0
# The signing tool of the commit being released: built by `build` into the
# release folder, and used from there by every later step.
tool=""
use_tool() {
  tool="$1/bin/offcut-release.exe"
  [ -f "$tool" ] || fail "$1 is not a release folder (no bin/offcut-release.exe)"
}
prefix="helper/v1"

say()  { echo "release: $*"; }
fail() { echo "release: STOP: $*" >&2; exit 1; }
sha()  { sha256sum < "$1" | cut -d' ' -f1; }
size() { stat -c %s "$1"; }

# The real update address, read from the helper's own source: one place.
base_of() {
  grep -m1 '^pub const UPDATE_BASE' "$1/crates/helper-core/src/update.rs" | cut -d'"' -f2
}
lock() { grep -m1 "^$2 " "$1/bundle/tools.lock" | cut -d' ' -f2- | tr -d '\r'; }

# The serial of the list that is public now; 0 when none is.
public_serial() {
  local base="$1" tmp code
  tmp="$(mktemp)"
  code="$(curl -sS -o "$tmp" -w '%{http_code}' -H 'Cache-Control: no-cache' "$base/manifest.json")" \
    || fail "the file host did not answer; the last public serial cannot be read"
  case "$code" in
    200) grep -o '"serial": *[0-9]*' "$tmp" | head -1 | grep -o '[0-9]*$' \
           || fail "the public list has no serial" ;;
    404) echo 0 ;;
    *) fail "the file host answered $code for the public list" ;;
  esac
  rm -f "$tmp"
}
recorded_serial() {
  [ -f "$record" ] || { echo 0; return; }
  grep -o '^serial=[0-9]*' "$record" | cut -d= -f2 | sort -n | tail -1 || echo 0
}

# Writes the list for the files in <out>/helper/v1 and checks them against it.
write_list() {
  local out="$1" src="$2" version="$3" base last_public last_signed last serial
  base="$(base_of "$src")"
  [ -n "$base" ] || fail "the update address is not in the source"
  last_public="$(public_serial "$base")"
  last_signed="$(recorded_serial)"
  last=$(( last_public > last_signed ? last_public : last_signed ))
  serial="${SERIAL:-$(( last + 1 ))}"
  [ "$serial" -gt "$last" ] || fail "serial $serial is not above the last one ($last_public public, $last_signed signed)"
  local args=(list "$out/$prefix" "$out/$prefix/manifest.json" --serial "$serial" --base "$base"
    --helper "$version" --min-version "${MIN_VERSION:-0.1.0}"
    --deno "$(lock "$src" deno_version)" --ffmpeg "$(lock "$src" ffmpeg_version)" --setup "$version")
  [ -z "${BLOCKED:-}" ]       || args+=(--blocked "$BLOCKED")
  [ -z "${YTDLP_MIN:-}" ]     || args+=(--ytdlp-min "$YTDLP_MIN")
  [ -z "${YTDLP_BLOCKED:-}" ] || args+=(--ytdlp-blocked "$YTDLP_BLOCKED")
  [ -z "${YTDLP_PIN:-}" ]     || args+=(--ytdlp-pin "$YTDLP_PIN")
  "$tool" "${args[@]}"
  "$tool" check "$out/$prefix/manifest.json" "$out/$prefix"
  {
    echo "list: serial $serial (public before: $last_public; signed before: $last_signed)"
    echo "list sha256: $(sha "$out/$prefix/manifest.json")"
  } >> "$out/release.txt"
}

# The helper in <out> must be the installer's build: it refuses every
# developer switch (a test build would start, so it gets ten seconds).
refuses_test_switches() {
  local exe="$1" switch code
  for switch in --fake "--update-base http://127.0.0.1:1"; do
    code=0
    # shellcheck disable=SC2086
    timeout 10 "$exe" $switch > /dev/null 2>&1 || code=$?
    [ "$code" = 2 ] || fail "$(basename "$exe") did not refuse $switch (exit $code): this is not the installer's build"
  done
}

build() {
  local commit="${1:?the commit to release}" out="${2:?the output folder}"
  [ ! -e "$out" ] || fail "$out already exists; a release gets a new folder"
  local free; free="$(df -BG --output=avail "$kit" | tail -1 | tr -dc 0-9)"
  [ "$free" -ge 10 ] || fail "only $free GB free on the kit's disk; 10 are wanted before a build"
  mkdir -p "$out"; out="$(cd "$out" && pwd)"
  local src="$out/src"

  say "1/6 a clean checkout of $commit"
  git clone --quiet --no-hardlinks "$repo" "$src"
  git -C "$src" -c advice.detachedHead=false checkout --quiet --detach "$commit"
  local head; head="$(git -C "$src" rev-parse HEAD)"
  [ -z "$(git -C "$src" status --porcelain)" ] || fail "the checkout is not clean"
  # The release is made by the script of the very commit being released.
  cmp -s "$0" "$src/tools/release.sh" || fail "this script is not the one in $commit: commit it first, or run the commit's own"

  say "2/6 the setup (tools against bundle/tools.lock, the installer's helper)"
  [ -z "${HELPER_FEATURES:-}" ] || fail "HELPER_FEATURES is set ($HELPER_FEATURES): a release is never a test build"
  # Its own, empty build folder: nothing compiled before, for any other
  # source or version, can find its way into a release.
  export CARGO_TARGET_DIR="$out/target"
  ( cd "$src" && tools/make-setup.sh "$out/build" ) | tail -2
  ( cd "$src" && cargo build --release --offline --locked -p release-tool ) 2>&1 | tail -1
  mkdir -p "$out/bin"
  cp "$CARGO_TARGET_DIR/release/offcut-release.exe" "$out/bin/offcut-release.exe"
  use_tool "$out"
  local bundle="$out/build/bundle/Offcut Helper"
  local exe="$bundle/offcut-helper.exe"
  local version; version="$(head -1 "$out/build/bundle/bundle.txt" | sed 's/^Offcut Helper //' | tr -d '\r')"
  [ -n "$version" ] || fail "the bundle does not say its version"
  local setup="$out/build/OffcutHelperSetup-$version.exe"
  [ -f "$setup" ] || fail "no setup file for version $version"

  say "3/6 what was built is what was meant"
  refuses_test_switches "$exe"
  local shown; shown="$(powershell.exe -NoProfile -Command "(Get-Item '$(cygpath -w "$exe")').VersionInfo.ProductVersion" | tr -d '\r')"
  case "$shown" in "$version"*) ;; *) fail "the helper's file says version $shown, the workspace says $version" ;; esac
  [ "$(sha "$bundle/tools/deno.exe")" = "$(lock "$src" deno_sha256)" ] || fail "deno.exe is not the locked one"
  [ "$(sha "$bundle/tools/ffmpeg.exe")" = "$(lock "$src" ffmpeg_sha256)" ] || fail "ffmpeg.exe is not the locked one"
  [ "$(sha "$bundle/tools/yt-dlp.exe")" = "$(lock "$src" ytdlp_sha256)" ] || fail "yt-dlp.exe is not the locked one"
  [ "$(sha "$setup")" = "$(tr -d '\r\n' < "$out/build/OffcutHelperSetup-$version.sha256")" ] || fail "the setup file changed after it was built"

  say "4/6 the files under their release names"
  mkdir -p "$out/$prefix"
  cp "$exe" "$out/$prefix/offcut-helper-$version.exe"
  cp "$bundle/tools/deno.exe" "$out/$prefix/deno-$(lock "$src" deno_version).exe"
  cp "$bundle/tools/ffmpeg.exe" "$out/$prefix/ffmpeg-$(lock "$src" ffmpeg_version).exe"
  cp "$setup" "$out/$prefix/OffcutHelperSetup-$version.exe"
  [ "$(sha "$out/$prefix/offcut-helper-$version.exe")" = "$(sha "$exe")" ] || fail "the helper's copy differs"
  [ "$(sha "$exe")" = "$(sha "$CARGO_TARGET_DIR/release/offcut-helper.exe")" ] || fail "the helper in the setup is not the one this build made"
  rm -rf "$out/target"

  say "5/6 the update list"
  {
    echo "Offcut Helper $version"
    echo "commit: $head"
    echo "built: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "yt-dlp in the setup: $(lock "$src" ytdlp_version)"
  } > "$out/release.txt"
  write_list "$out" "$src" "$version"

  say "6/6 done. The files:"
  ( cd "$out/$prefix" && for f in *; do printf '  %12s  %s  %s\n' "$(size "$f")" "$(sha "$f")" "$f"; done ) | tee -a "$out/release.txt"
  say "next: tools/release.sh scan $out; the install check on $setup; then tools/release.sh sign $out"
}

relist() {
  local old="${1:?the release folder to take the files from}" out="${2:?the output folder}"
  [ -d "$old/$prefix" ] && [ -d "$old/src" ] || fail "$old is not a release folder"
  [ ! -e "$out" ] || fail "$out already exists"
  old="$(cd "$old" && pwd)"
  mkdir -p "$out/$prefix"; out="$(cd "$out" && pwd)"
  use_tool "$old"
  cp -r "$old/bin" "$out/bin"
  "$tool" check "$old/$prefix/manifest.json" "$old/$prefix" > /dev/null || fail "the files in $old no longer fit their list"
  cp -r "$old/src" "$out/src"
  local f
  for f in "$old/$prefix"/*.exe; do cp "$f" "$out/$prefix/"; done
  local version; version="$(head -1 "$old/release.txt" | sed 's/^Offcut Helper //')"
  { sed -n 1,4p "$old/release.txt"; echo "a new list for the files of $(basename "$old")"; } > "$out/release.txt"
  write_list "$out" "$out/src" "$version"
  say "next: tools/release.sh sign $out"
}

scan() {
  local out="${1:?the release folder}" mp="${PROGRAMFILES:-C:/Program Files}/Windows Defender/MpCmdRun.exe"
  [ -f "$mp" ] || fail "Microsoft Defender's MpCmdRun.exe is not at $mp"
  local f code said verdict bad=0
  for f in "$out/$prefix"/*.exe "$out/build/bundle/Offcut Helper/tools/yt-dlp.exe"; do
    [ -f "$f" ] || continue
    code=0
    said="$(MSYS_NO_PATHCONV=1 "$mp" -Scan -ScanType 3 -File "$(cygpath -w "$f")" -DisableRemediation 2>&1)" || code=$?
    # Clean only when Defender says so in words: a scan that could not run is not a clean one.
    if [ "$code" = 0 ] && printf '%s' "$said" | grep -q "found no threats"; then verdict=clean; else verdict="not-clean($code)"; bad=1; fi
    say "Defender: $verdict  $(basename "$f")"
    echo "defender $verdict $(basename "$f") $(sha "$f")" >> "$out/release.txt"
  done
  [ "$bad" = 0 ] || fail "Defender did not call every file clean: see docs/releasing.md, 'If antivirus flags a file'"
}

sign() {
  local out="${1:?the release folder}"
  local list="$out/$prefix/manifest.json"
  [ -f "$list" ] || fail "no list in $out"
  [ ! -f "$list.sig" ] || fail "this list is already signed"
  use_tool "$out"
  "$tool" check "$list" "$out/$prefix"
  refuses_test_switches "$(ls "$out/$prefix"/offcut-helper-*.exe | tail -1)"
  "$tool" sign "$list" "$key" "$record"
  "$tool" verify "$list"
  echo "signed: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$out/release.txt"
  say "next: tools/release.sh plan $out   (and, after the founder's yes: upload)"
}

# ---- the file host ----

cache_for() { # by file name
  case "$1" in
    manifest.json | manifest.json.sig) echo "no-cache" ;;
    *) echo "public, max-age=31536000, immutable" ;;
  esac
}
type_for() {
  case "$1" in
    *.json) echo "application/json" ;;
    *.sig)  echo "text/plain; charset=utf-8" ;;
    *.exe)  echo "application/octet-stream" ;;
    *) fail "no content type for $1" ;;
  esac
}

# What may ever be sent: plain names, straight under helper/v1, no test build.
may_send() {
  local name="$1"
  case "$name" in
    *[!A-Za-z0-9._-]* | "" | .*) fail "not a name for the file host: $name" ;;
    *FAKE* | *TEST* | *fake* | *test* | *debug*) fail "a test file is never uploaded: $name" ;;
    manifest.json | manifest.json.sig | offcut-helper-*.exe | deno-*.exe | ffmpeg-*.exe | OffcutHelperSetup-*.exe) ;;
    *) fail "not a release file: $name" ;;
  esac
}

load_credentials() {
  local name value
  for name in ASSET_S3_ENDPOINT ASSET_S3_BUCKET ASSET_S3_ACCESS_KEY_ID ASSET_S3_SECRET_ACCESS_KEY; do
    if [ -z "${!name:-}" ] && [ -n "${HELPER_ENV_FILE:-}" ]; then
      [ -f "$HELPER_ENV_FILE" ] || fail "HELPER_ENV_FILE is not a file"
      # Only this one line of the file is read; the file is never run.
      value="$(grep -m1 "^$name=" "$HELPER_ENV_FILE" | cut -d= -f2- | tr -d '\r')" || true
      value="${value%\"}"; value="${value#\"}"
      printf -v "$name" '%s' "$value"
    fi
    [ -n "${!name:-}" ] || fail "$name is not set"
  done
}

# One file to the host. <mode> is `new` (refused if the name exists) or
# `replace` (the list and its signature only).
put() {
  local file="$1" mode="$2" name code
  name="$(basename "$file")"
  may_send "$name"
  local extra=()
  case "$mode" in
    new) extra=(--header "If-None-Match: *") ;;
    replace) case "$name" in manifest.json | manifest.json.sig) ;; *) fail "$name is never replaced" ;; esac ;;
    *) fail "put: $mode" ;;
  esac
  code="$(printf 'user = "%s:%s"\n' "$ASSET_S3_ACCESS_KEY_ID" "$ASSET_S3_SECRET_ACCESS_KEY" \
    | curl --config - --silent --show-error \
        --aws-sigv4 "aws:amz:${ASSET_S3_REGION:-auto}:s3" \
        --header "x-amz-content-sha256: $(sha "$file")" \
        --header "Cache-Control: $(cache_for "$name")" \
        --header "Content-Type: $(type_for "$name")" \
        "${extra[@]}" \
        --upload-file "$file" --output /dev/null --write-out '%{http_code}' \
        "${ASSET_S3_ENDPOINT%/}/$ASSET_S3_BUCKET/$prefix/$name")" || fail "the upload of $name did not finish"
  case "$code" in
    200) say "sent      $name" ;;
    412) fail "$name is already on the host: a published file is never overwritten" ;;
    *) fail "the host answered $code for $name" ;;
  esac
}

# Is this versioned file already public? Prints `absent`, `same` or `different`.
public_state() {
  local file="$1" url="$2" tmp code
  tmp="$(mktemp)"
  code="$(curl -sS -o "$tmp" -w '%{http_code}' "$url")" || fail "the file host did not answer for $(basename "$file")"
  case "$code" in
    404) echo absent ;;
    200) if [ "$(sha "$tmp")" = "$(sha "$file")" ]; then echo same; else echo different; fi ;;
    *) rm -f "$tmp"; fail "the file host answered $code for $(basename "$file")" ;;
  esac
  rm -f "$tmp"
}

# Everything an upload relies on, checked again; prints the plan.
ready() {
  local out="$1" list="$out/$prefix/manifest.json"
  [ -f "$list" ] && [ -f "$list.sig" ] || fail "the list in $out is not signed yet"
  use_tool "$out"
  "$tool" verify "$list" > /dev/null || fail "the list's signature is not the founder's"
  "$tool" check "$list" "$out/$prefix" > /dev/null || fail "the files no longer fit the list"
  refuses_test_switches "$(ls "$out/$prefix"/offcut-helper-*.exe | tail -1)"
  local base; base="$(base_of "$out/src")"
  local now new
  now="$(public_serial "$base")"
  new="$(grep -o '"serial": *[0-9]*' "$list" | head -1 | grep -o '[0-9]*$')"
  [ "$new" -gt "$now" ] || fail "the public list has serial $now; this one ($new) is not above it"
  say "the list: serial $new (public now: $now)"
  local what name bytes sum url state
  : > "$out/.states"
  while read -r what name bytes sum url; do
    may_send "$name"
    case "$url" in "$base/$name") ;; *) fail "$name would not be at its address in the list" ;; esac
    state="$(public_state "$out/$prefix/$name" "$url")"
    [ "$state" != different ] || fail "$name is already public with other bytes: a published file is never overwritten"
    echo "$name $state" >> "$out/.states"
    printf '  %-9s %12s bytes  %s\n            sha256 %s\n            %s\n' \
      "$( [ "$state" = same ] && echo "there" || echo "to send" )" "$bytes" "$name" "$sum" "$url"
  done < <("$tool" names "$list")
  printf '  %-9s %12s bytes  %s\n            %s\n' "to send" "$(size "$list.sig")" manifest.json.sig "$base/manifest.json.sig"
  printf '  %-9s %12s bytes  %s\n            %s\n' "to send" "$(size "$list")" manifest.json "$base/manifest.json"
}

plan() {
  local out="${1:?the release folder}"
  out="$(cd "$out" && pwd)"
  ready "$out"
  rm -f "$out/.states"
  say "nothing was sent."
}

upload() {
  local out="${1:?the release folder}" list
  out="$(cd "$out" && pwd)"; list="$out/$prefix/manifest.json"
  ready "$out"
  load_credentials
  local what name bytes sum url
  # The files first: a list must never name a file that is not there yet.
  while read -r what name bytes sum url; do
    if grep -qx "$name same" "$out/.states"; then
      say "there     $name"
    else
      put "$out/$prefix/$name" new
    fi
  done < <("$tool" names "$list")
  # Then the signature, then the list: the last step is the one that
  # switches the release on.
  put "$list.sig" replace
  put "$list" replace
  rm -f "$out/.states"
  echo "uploaded: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$out/release.txt"
  public "$out"
}

public() {
  local out="${1:?the release folder}" list
  out="$(cd "$out" && pwd)"; list="$out/$prefix/manifest.json"
  local base; base="$(base_of "$out/src")"
  local dir="$out/public"
  use_tool "$out"
  rm -rf "$dir"; mkdir -p "$dir"
  local what name bytes sum url f
  for f in manifest.json manifest.json.sig; do
    curl -sS --fail -H 'Cache-Control: no-cache' -o "$dir/$f" "$base/$f" || fail "$f is not public"
    cmp -s "$dir/$f" "$out/$prefix/$f" || fail "the public $f is not this release's"
  done
  while read -r what name bytes sum url; do
    curl -sS --fail -o "$dir/$name" "$url" || fail "$name is not public"
  done < <("$tool" names "$dir/manifest.json")
  "$tool" verify "$dir/manifest.json"
  "$tool" check "$dir/manifest.json" "$dir"
  for f in manifest.json "$(basename "$(ls "$out/$prefix"/offcut-helper-*.exe | tail -1)")"; do
    say "headers of $f: $(curl -sS -I "$base/$f" | tr -d '\r' | grep -i '^cache-control:\|^content-type:' | tr '\n' ' ')"
  done
  echo "public and checked: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$out/release.txt"
  rm -rf "$dir"
  say "public, downloaded back and the same: $base"
}

case "$cmd" in
  build)  build "${2:-}" "${3:-}" ;;
  relist) relist "${2:-}" "${3:-}" ;;
  scan)   scan "${2:-}" ;;
  sign)   sign "${2:-}" ;;
  plan)   plan "${2:-}" ;;
  upload) upload "${2:-}" ;;
  public) public "${2:-}" ;;
  *) sed -n 2,20p "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
