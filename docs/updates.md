# Updates: how they work, and the update list

Written with H14 (2026-12-17). **How a release is made, uploaded and taken back: `docs/releasing.md`** (H16); this page is what it builds on.

## In plain words

- The installed helper looks for updates by itself: 3 seconds after it starts, and at most once every 6 hours after that. It never asks the user anything.
- It reads **one small file, the update list** (`manifest.json`), from Offcut's file host. The list is **signed by the founder**. A helper believes a list only if the signature fits the public key built into it. Nobody else, not the file host and not GitHub, can make a helper install anything.
- The list says which helper version is current and where its file is, the lowest helper version still allowed, which versions are withdrawn, and which Deno and ffmpeg to have. For yt-dlp it can block or pin a version.
- **yt-dlp** is taken straight from yt-dlp's official releases on GitHub, the newest one, unless the list says otherwise. The helper checks **yt-dlp's own signature** (yt-dlp's public key is built in) before it keeps the file.
- Nothing is ever run before it is verified. After that, each tool must also report the version it was fetched as.
- Downloads wait while a video is being downloaded.
- **The helper's own new version** is fetched and kept ready. It takes the old one's place when the helper quits (it quits by itself after 10 idle minutes), or at the next start. If the page asked for the update ("Update now"), or this version was withdrawn, it goes in at the first idle moment and the helper starts again by itself, on the same port, in a few seconds.
- A Store build has no updater: the Store replaces the whole package.

## Where the files are

| What | Where |
|---|---|
| The update list | `https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1/manifest.json` |
| Its signature | the same address with `.sig` added |
| The helper, Deno and ffmpeg files | anywhere on the hosts below; the list names each address |
| yt-dlp | `https://github.com/yt-dlp/yt-dlp/releases` (official) |

The updater can reach only: Offcut's file host (`pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev`), `github.com`, `release-assets.githubusercontent.com` and `objects.githubusercontent.com`, over HTTPS. It is a separate door from the YouTube one: neither can reach the other's hosts.

## The update list

```json
{
  "format": 1,
  "serial": 3,
  "helper": {
    "version": "0.1.1",
    "min_version": "0.1.0",
    "blocked": [],
    "file": {
      "url": "https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1/offcut-helper-0.1.1.exe",
      "size": 12345678,
      "sha256": "…64 hex characters…"
    }
  },
  "ytdlp": { "min_version": "2026.12.12", "blocked": [], "pin": null },
  "deno": {
    "version": "2.9.9",
    "file": { "url": "https://…/helper/v1/deno-2.9.9.exe", "size": 123456789, "sha256": "…" }
  },
  "ffmpeg": {
    "version": "9.0.3",
    "file": { "url": "https://…/helper/v1/ffmpeg-9.0.3.exe", "size": 2186752, "sha256": "…" }
  }
}
```

- `format`: 1. A helper ignores a list with a higher number (it keeps working from the last list it accepted).
- `serial`: a number that **goes up with every list published**. A helper never accepts a list with a lower serial than the last one it accepted, so an old list cannot be played back.
- `helper.version`: installed only if it is **higher** than the running version. Never lower, never equal.
- `helper.min_version` and `helper.blocked`: a helper below the first, or named in the second, stops starting new work (`helper_outdated`: the page shows the update card), updates itself at once if a newer version is offered, and starts again.
- `helper.file`: the helper's `.exe` alone (not the setup file).
- `ytdlp` (every field may be left out): `min_version` and `blocked` keep a bad yt-dlp from being fetched; `pin` names the one version to have, and may be lower than the installed one.
- `deno`, `ffmpeg`: the version is a floor. An installed tool that is missing or older is replaced by the file named; a newer one is kept. Each file is the tool's `.exe` alone.
- Fields a helper does not know are ignored, so the list can grow.

## What the founder does to publish one

One script does it, step by step, with a stop before each thing that cannot be taken back: **`docs/releasing.md`**. In short:

1. `tools/release.sh build <commit> <folder>`: the files under their release names and the list, with every size and SHA-256 read from the files and the next serial.
2. `tools/release.sh scan <folder>`, and the install check on the setup file.
3. `tools/release.sh sign <folder>`: the founder's signature. The tool refuses a list a helper could not read, a list whose files are not at the real address, and a serial that was signed before (it keeps a record of every serial).
4. `tools/release.sh plan <folder>`: what would be sent, and where. Then `upload`: the files, then `manifest.json.sig`, then `manifest.json` last; everything is downloaded back and compared.

**Withdrawing a bad helper release, and holding back a yt-dlp:** a new list for the files already public (`tools/release.sh relist`), with the bad version in `blocked` or yt-dlp's in `ytdlp.blocked` or `ytdlp.pin`: the table in `docs/releasing.md`.

**The list may also name the setup file** (`"setup": { "version", "file" }`). Helpers ignore it; it puts the setup's checksum under the founder's signature.

## The signing key

- Private key: `C:/Users/Mayan/offcut-helper-keys/manifest-private.txt`. It is never printed, never uploaded, never in the repository, never in CI. **Keep two copies in two safe places.** Whoever holds it can update every installed helper; if it is lost, installed helpers can never be updated again (users would have to install a new setup by hand). What to do if it is lost or someone else may have it: `docs/releasing.md`.
- Public key: `keys/manifest-public.txt`, built into the helper.
- yt-dlp's public key: `keys/yt-dlp-public.asc`, as yt-dlp publishes it.

## The one real check

`cargo test -p helper-core --lib real_ytdlp -- --ignored --nocapture` fetches yt-dlp's newest official release from GitHub through the helper's own steps and checks the signature (about 24 MB). It is run by hand, never in CI.
