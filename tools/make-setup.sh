#!/usr/bin/env bash
# Builds the setup program (plan H13): the bundle (tools/make-bundle.sh),
# then Inno Setup's compiler on installer/offcut-helper.iss.
#
#   tools/make-setup.sh <out> [--fake]
#
# Writes <out>/OffcutHelperSetup-<version>.exe and its SHA-256 beside it.
# With --fake the helper inside accepts `--fake` (for tools/setup-e2e.py
# only); the file is then named ...-FAKE-TEST.exe and must never be released.
#
# Inno Setup 6 is looked for in the user's own programs folder; ISCC names
# another place.
set -euo pipefail

out="${1:?the output folder}"
fake="${2:-}"
repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"

iscc="${ISCC:-$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe}"
[ -f "$iscc" ] || { echo "make-setup: Inno Setup's ISCC.exe is not at $iscc" >&2; exit 1; }

suffix=""
if [ "$fake" = "--fake" ]; then
  export HELPER_FEATURES=fake
  suffix="-FAKE-TEST"
elif [ -n "$fake" ]; then
  echo "make-setup: not understood: $fake" >&2; exit 1
fi

mkdir -p "$out"
bundle="$out/bundle$suffix"
version="$(tools/make-bundle.sh "$bundle" | tail -1 | tr -d '\r')"
name="OffcutHelperSetup-$version$suffix"

# Git Bash would rewrite arguments that start with "/": switched off here.
MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' "$iscc" /Qp \
  "/DAppVersion=$version" \
  "/DBundleDir=$(cygpath -w "$bundle/Offcut Helper")" \
  "/DOutputName=$name" \
  "/O$(cygpath -w "$out")" \
  "$(cygpath -w "$repo/installer/offcut-helper.iss")"

sha256sum "$out/$name.exe" | cut -d' ' -f1 > "$out/$name.sha256"
echo "make-setup: $out/$name.exe ($(( $(stat -c %s "$out/$name.exe") / 1048576 )) MB, sha256 $(cat "$out/$name.sha256"))"
