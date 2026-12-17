#!/usr/bin/env bash
# Tries tools/weekly-check.ps1 itself with no real call: a developer's
# helper started as the fake helper (contract §11) and the contract's
# scripted videos (§10). Run in Git Bash, from the repo, after
# `cargo build -p helper-app`:
#
#   tools/weekly-check-test.sh
set -uo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
kit="${KIT:-C:/Users/Mayan/offcut-helper-kit}"
helper="$(cygpath -w "${CARGO_TARGET_DIR:-$kit/target}/debug/offcut-helper.exe")"
tools="$(cygpath -w "$kit/bundle-tools")"
work="$(mktemp -d)"
failed=0

run() { # <link or empty> -> the script's exit code; its screen text in $work/out.txt
  OFFCUT_HELPER_CHECK_LINK="$1" powershell.exe -NoProfile -ExecutionPolicy Bypass \
    -File "$(cygpath -w "$repo/tools/weekly-check.ps1")" -Helper "$helper" -Tools "$tools" \
    -Kit "$(cygpath -w "$work")" -Fake -NoPause < /dev/null > "$work/out.txt" 2>&1
}
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; failed=1; sed 's/^/        /' "$work/out.txt"; fi; }
last() { tail -1 "$work/weekly/log.txt" | tr -d '\r'; }

run "https://www.youtube.com/watch?v=FAKEok00002"; code=$?
check "a good video: PASS, exit 0" '[ "$code" = 0 ] && grep -q "^RESULT: PASS" "$work/out.txt"'
check "its log line: PASS, no code, the versions, the size" 'last | grep -Eq " PASS code=- build=fake helper=[0-9.]+ ytdlp=.* bytes=[1-9][0-9]*$"'

run "https://www.youtube.com/watch?v=FAKEprivat1"; code=$?
check "a refused video: FAIL, exit 1, the contract code on the screen" '[ "$code" = 1 ] && grep -q "private" "$work/out.txt" && grep -q "^RESULT: FAIL" "$work/out.txt"'
check "its log line: FAIL code=private" 'last | grep -q " FAIL code=private "'

run ""; code=$?
check "no link: FAIL, and it says where to put one" '[ "$code" = 1 ] && grep -q "link.txt" "$work/out.txt"'
check "three log lines" '[ "$(wc -l < "$work/weekly/log.txt")" = 3 ]'

# Nothing that names a video on the screen or in the log.
cat "$work/out.txt" "$work/weekly/log.txt" > "$work/all.txt"
check "no link and no video ID anywhere in what it wrote" '! grep -Eiq "youtu|watch\?v|FAKEok|FAKEpr|https?://" "$work/all.txt"'
rm -rf "$work"
exit "$failed"
