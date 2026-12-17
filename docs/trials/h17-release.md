# H17: the real run on the installed helper, and release v0.1 (2026-12-17)

Run on this PC (`d1`, the founder's own connection) with the helper **installed by its setup file**, not a developer's build. Videos are A, B and C as in `phase2-real-run.md`; no link, ID or title is recorded here. Every downloaded file was checked, then deleted. The fresh-machine tests in the two virtual machines are not in this note: they wait for the Windows images (see the end).

## The 3-hour run (plan §6 line 4)

B, 3 h 19 min, the whole video at 1080p, through the installed helper:

| | |
|---|---|
| Ready in | **961.6 s** (16 min), average 16.6 Mbit/s, peak 51.4 Mbit/s |
| The file | 1,995,898,209 bytes; H.264 1920×1080 at 29.97 fps and AAC, both starting at 0; 11,950.5 s |
| **Disk peak in the helper's folder** | 3,955,172,053 bytes = **1.98 × the file** (the limit is 2.2 ×) |
| Handed over | the checksum the helper gave matched the bytes served; a `Range` request answered `206`; the whole file was served in 7.4 s |
| After `received` | `204`, the job is gone (`404`), 0 bytes left in the helper's folder |
| Offcut's file check (`route_probe`) | refused **for its length only** (`Duration`), on both pages: Offcut's limit is 45 minutes today. Format, size and frame rate are inside the limits. |

## Cancel (plan §6 line 7)

The same job, cancelled about 10 s in (56 MB on disk): `DELETE` answered `204`, the job was gone at once (`404`), and the helper's folder was back to 0 bytes.

## Six parts, 1080p and 720p (plan §6 lines 2 and 5)

One minute asked from each video (5:00 to 6:00); the helper cuts on the video's own fragment edges, so each file is a little longer.

| Video | Details | 1080p | 720p | Offcut's check, clip page and long page |
|---|---|---|---|---|
| A (30 fps, 20 dubbed languages) | 13.2 s | 15.2 s, 15.1 MB, 68.5 s | 8.1 s, 7.9 MB | accepted, both, at both sizes |
| B (30 fps, 3 h 19 min) | 8.0 s | 14.2 s, 10.2 MB, 63.0 s | 5.1 s, 2.6 MB | accepted, both, at both sizes |
| C (60 fps) | 9.5 s | 38.5 s, 46.0 MB, 66.6 s | 29.4 s, 27.7 MB | accepted, both, at both sizes |

For all six: the checksum matched, `Range` answered `206`, `received` answered `204`, the job was gone after and nothing was left on disk. The sound was the original voice each time (A offers 20 dubbed tracks; the helper took the original).

## Release v0.1

The release called v0.1 is **version 0.1.1**; 0.1.0 exists only as the step before it, so that the self-update could be proven on the real host with the real key (the founder's answer). All files are under `https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1/`:

| File | Bytes | SHA-256 |
|---|---|---|
| `offcut-helper-0.1.0.exe` | 1,306,624 | `bdc98bc7578914d5f540f76d88328abd7dadd4c8b83bf9b5cde4b85f6d92ccc8` |
| `OffcutHelperSetup-0.1.0.exe` | 56,673,134 | `53f9cd5463747fc1ce089b8becae118f21109cee6b47d9497c55d59d639a9beb` |
| `offcut-helper-0.1.1.exe` | 1,306,624 | `040f349e8bfa8903210552a3b7c8163b861e731dd12315fa3fc29e141a08edd3` |
| `OffcutHelperSetup-0.1.1.exe` | 56,671,896 | `ca3373c6c0a6d00cb1eb6472d765dffcc149d48f7a62d98ef9dadfb0503f52aa` |
| `deno-2.9.9.exe` | 101,419,296 | `0c4af03c7512cd49fb3133539a75d4df13359ea4dc60fbf0029c8303ec061b88` |
| `ffmpeg-9.0.3.exe` | 2,186,752 | `ea4164ad42886f0c9a5238fd87ff56dc8d5323830c19abf7ecd4061aa702c30a` |
| `manifest.json`, `manifest.json.sig` | 1,135 and 129 | the list now public is serial 3 |

0.1.0 was built from commit `09564a4`, 0.1.1 from `acaa9a7`, each by `tools/release.sh build` from a clean checkout in an empty build folder. Microsoft Defender on this PC called every program file clean, yt-dlp's included.

### The three lists the founder's key signed

| Serial | Says | SHA-256 of the list | Public |
|---|---|---|---|
| 1 | helper 0.1.0 | `a525fee4295724203b65929e2344f0d097ce231738f0c36f468d0cbc335efe98` | replaced by 2 |
| 2 | helper 0.1.1 | `f95560afc44f7ec8f64d7f9157d6615dc269907f929d3d2a1373a992152bae2a` | replaced by 3 |
| 3 | helper 0.1.1, **0.1.0 withdrawn** | `5cbc9ba2d01eae3115d1bf86b788b67eae73dea67c62fc0d1d480fd828db3f72` | **the public list** |

All three: lowest allowed helper 0.1.0, Deno 2.9.9, ffmpeg 9.0.3, nothing said about yt-dlp. The founder saw the exact files, sizes, checksums and addresses and said yes before the first upload. Each list was signed just before its upload, never earlier, and each upload was downloaded back over the public address and compared (signature good, every file the same). The record of serials is in the kit (`release/signed-serials.txt`).

### The proofs on the real host (plan §6 line 8)

| | What happened |
|---|---|
| **Install from the public file** | `OffcutHelperSetup-0.1.0.exe`, downloaded over the public address and the same as the release's file byte for byte, installed silently in 8.3 s with no admin prompt. Started by its link, the helper read list 1 from the real host through Windows' own downloader (`update_list serial=1 helper=0.1.0 outdated=0`) and its three tools ran (yt-dlp 2026.12.12, Deno 2.9.9, ffmpeg 9.0.3). |
| **The helper updates itself** | With list 2 public, the installed 0.1.0 was asked (`POST /v1/update`): `downloading` at 5.2 s, `ready` at 7.2 s, and at **7.7 s** it answered as **0.1.1 on the same port**. Its log: `update_list serial=2`, `helper_ready`, `helper_replaced`, `quit why=update`, `start version=0.1.1 … after_update=1`. |
| **A withdrawn release** | With list 3 public, after a full uninstall, 0.1.0 was installed fresh. Unasked, 5 s after its first start it read list 3 (`outdated=1`), fetched 0.1.1 and was running as 0.1.1 **18 s after its first start**. |
| **The weekly check, for real** | `tools/weekly-check.ps1` on the self-updated 0.1.1: details in 15.2 s, a 20-second part in 2.4 s (2.7 MB), checksum right, accepted by Offcut's file check, the helper's copy gone. `PASS`, one line in the kit's `weekly/log.txt`. |
| **The idle quit** | Seen in the log on the way: 10 minutes after its last call the helper quit (`quit why=idle`), twice. |
| **Uninstall** | After each proof: exit 0; the program folder, the data folder and the link's registry key were gone. This also holds for a copy that had updated itself. |

A withdrawn version with nothing newer to move to (`helper_outdated`, `426`), a replayed older list, a stranger's signature, and the yt-dlp block, pin and missing-tool cases were proven in the rehearsal on a pretend host with a throwaway key (27 of 27, Entry 25), not with the real key: the real key signs only lists that should stand for ever.

### What the public address did

- **It is slow and uneven from this PC.** On a line that measured 5.5 MB/s against Cloudflare's own speed test at the same minute, the setup file (57 MB) came at between **0.23 and 1.3 MB/s**: whole downloads took 78 s, 203 s and 252 s. The helper's own program (1.3 MB) took 2 to 16 s. A new user may wait one to four minutes for the setup. This is the `r2.dev` "development" address reading straight from the bucket with no cache in front; a domain of Offcut's own in front of the same bucket would be cached at Cloudflare's edge. That is the founder's decision (it needs a domain and a helper release that knows the new address, `docs/releasing.md`).
- **It refuses one kind of client by name.** A download with Python's built-in client was answered `403`; curl, a browser's name and no name at all were answered `200`, and so was the helper (Windows' own downloader). Nothing to change in the helper; a script that checks the address must not use Python's default name.
- Headers as set: the list `no-cache`, versioned files `public, max-age=31536000, immutable`; `Accept-Ranges: bytes`. A replaced list was seen at once every time.
- The upload: 160 MB in about 6 minutes for the first release; a file that is already there with the same bytes is not sent again (the two tools were sent once).

## Real calls

| | Details calls | Downloaded |
|---|---|---|
| The 3-hour run, the cancel, the six parts | 3 | about 2.22 GB |
| The weekly check | 1 | 2.7 MB |
| **Total, of the 15 calls and 3 GB the founder allowed** | **4** | **about 2.22 GB** |

## Found and fixed

1. **A release must not share a build folder** (Entry 26, `09564a4`): the rehearsal's scratch build had left a stale file in the shared folder and the next real build failed at the link step. A release now builds in its own empty folder and removes it.
2. **My own proof script named the program folder wrongly** once, so one "uninstall, then install 0.1.0" ran the 0.1.0 setup over an installed 0.1.1 instead. That copy kept the list it had fetched under an hour before (a helper asks the host again only after 6 hours, or when asked), so it did not see list 3. The script was corrected and the proof repeated from a real uninstall; the result above is the repeat. The side fact stands: **a withdrawal reaches a running copy within 6 hours, not at once**, as `docs/updates.md` says.

Nothing in the helper's own code needed a change in this step.

## Not done here

- **The fresh machines** (plan §6 lines 1, 9, 10 and 11 on a new machine; Chrome and Edge; Smart App Control; a user name with non-English letters; a network drop): VirtualBox's installer is downloaded and verified, not installed. Microsoft's site refuses an automated download of the Windows images, so the founder downloads the two images by hand; they had not arrived when this was written.
