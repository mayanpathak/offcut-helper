"""Writes the notices of the Rust libraries built into offcut-helper.exe (H12).

    cargo metadata --format-version 1 --offline --filter-platform x86_64-pc-windows-msvc \
      | python -I tools/helper-crates.py <out.txt>

It walks from `helper-app` over its normal and build dependencies (never the
test-only ones) and copies each library's own licence files from Cargo's
local copy of its source, so the texts are the authors' own.
"""

import json
import os
import sys

ROOT = "helper-app"
WANTED = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")


def main():
    out_path = sys.argv[1]
    meta = json.load(sys.stdin)
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(p["id"] for p in meta["packages"] if p["name"] == ROOT)

    seen, queue = set(), [root]
    while queue:
        pid = queue.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            kinds = {k["kind"] for k in dep["dep_kinds"]}
            if kinds - {"dev"}:
                queue.append(dep["pkg"])

    others = sorted(
        (by_id[i] for i in seen if by_id[i]["source"]),
        key=lambda p: (p["name"], p["version"]),
    )
    lines = [
        "The Rust libraries built into offcut-helper.exe",
        "",
        "Each is used under the licence its authors offer (where they offer a choice,",
        "the MIT licence). Their own licence files follow, one library after another.",
        "The Rust standard library, also built in, is under the MIT licence or the",
        "Apache License 2.0: https://github.com/rust-lang/rust/blob/master/COPYRIGHT",
        "",
    ]
    for p in others:
        lines.append(f"{p['name']} {p['version']}: {p.get('license') or 'see its files'}")
    for p in others:
        folder = os.path.dirname(p["manifest_path"])
        files = sorted(
            f for f in os.listdir(folder) if f.upper().startswith(WANTED) and os.path.isfile(os.path.join(folder, f))
        )
        if not files:
            print(f"helper-crates: {p['name']} {p['version']} has no licence file", file=sys.stderr)
            return 1
        for name in files:
            lines += ["", "=" * 78, f"{p['name']} {p['version']}: {name}", "=" * 78, ""]
            with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as f:
                lines.append(f.read().replace("\r\n", "\n").rstrip())
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print(f"helper-crates: {len(others)} libraries")
    return 0


if __name__ == "__main__":
    sys.exit(main())
