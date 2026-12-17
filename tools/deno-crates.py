"""Lists the Rust libraries inside deno.exe with each one's licence (H12).

Deno publishes its own licence but no notice file for the libraries built
into it (audit G-2). This reads Deno's `Cargo.lock` at the bundled version's
tag and asks crates.io for each library's licence, one request a second.

    python -I tools/deno-crates.py <Cargo.lock> <cache.json> <out.txt> <deno version>

The cache file lives in the kit, so a second run asks only for what is new.
The output is committed as `licenses/deno/crates.txt`.
"""

import json
import sys
import time
import urllib.error
import urllib.request

API = "https://crates.io/api/v1/crates/{name}/{version}"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def packages(lock_text):
    """Every `[[package]]` of a Cargo.lock: (name, version, source)."""
    found, current = [], None
    for raw in lock_text.splitlines():
        line = raw.strip()
        if line == "[[package]]":
            current = {}
            found.append(current)
        elif current is not None and " = " in line and not line.startswith("["):
            key, value = line.split(" = ", 1)
            if key in ("name", "version", "source"):
                current[key] = value.strip('"')
    return [(p["name"], p["version"], p.get("source", "")) for p in found if "name" in p]


def licence(name, version):
    request = urllib.request.Request(
        API.format(name=name, version=version),
        headers={"User-Agent": "licence-notice-builder", "Accept": "application/json"},
    )
    for wait in (0, 5, 30):
        time.sleep(wait)
        try:
            with urllib.request.urlopen(request, timeout=30) as answer:
                return json.load(answer)["version"].get("license") or "not stated"
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return "not found on crates.io"
        except (urllib.error.URLError, TimeoutError, KeyError, ValueError):
            pass
    return None


def main():
    lock_path, cache_path, out_path, deno_version = sys.argv[1:5]
    with open(lock_path, encoding="utf-8") as f:
        every = packages(f.read())
    try:
        with open(cache_path, encoding="utf-8") as f:
            cache = json.load(f)
    except (OSError, ValueError):
        cache = {}

    from_registry = [(n, v) for n, v, s in every if s == REGISTRY]
    others = [(n, v, s) for n, v, s in every if s != REGISTRY]
    missing = 0
    for i, (name, version) in enumerate(from_registry):
        key = f"{name} {version}"
        if key not in cache:
            got = licence(name, version)
            if got is None:
                missing += 1
                continue
            cache[key] = got
            time.sleep(1.0)
            if i % 25 == 0:
                with open(cache_path, "w", encoding="utf-8") as f:
                    json.dump(cache, f, indent=0, sort_keys=True)
                print(f"{i + 1} of {len(from_registry)}", flush=True)
    with open(cache_path, "w", encoding="utf-8") as f:
        json.dump(cache, f, indent=0, sort_keys=True)
    if missing:
        print(f"{missing} libraries got no answer; run again", flush=True)
        return 1

    lines = [
        f"The Rust libraries built into deno.exe {deno_version}",
        "",
        "Read from Deno's own Cargo.lock at the tag v" + deno_version + ":",
        f"https://github.com/denoland/deno/blob/v{deno_version}/Cargo.lock",
        "Each library's licence is the one its authors state on crates.io; its",
        "source and full licence text are at https://crates.io/crates/<name>/<version>.",
        "The list holds every library the lock file names, for every system Deno is",
        "built for, so some are not in the Windows program.",
        "",
        f"{len(from_registry)} libraries from crates.io:",
        "",
    ]
    for name, version in sorted(from_registry):
        lines.append(f"{name} {version}: {cache[f'{name} {version}']}")
    lines += ["", f"{len(others)} others (Deno's own parts, under Deno's MIT licence, or fetched from the place named):", ""]
    for name, version, source in sorted(others):
        lines.append(f"{name} {version}" + (f": {source}" if source else ""))
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print(f"written: {len(from_registry)} + {len(others)}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
