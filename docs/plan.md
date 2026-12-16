# Offcut Helper — plan v1 (2026-12-16)

The founder's consultation of 2026-12-16 set every decision below. This plan replaces the "Plan" list in `CLAUDE.md` where they differ.

## 1. What we are building

A small Windows program. The Offcut page starts it when needed. It downloads a YouTube video **on the user's own connection**, joins video and sound into one MP4, and hands the file to the page. The page gives it to Offcut's `DropZone` `onFile(file: File)`, exactly as a dropped file. It can also fetch YouTube's captions, and download only chosen time ranges ("smart download"), for Offcut's later long-podcast work.

## 2. Decisions (founder, 2026-12-16)

| # | Decision |
|---|---|
| D-1 | **Zero fees** for users and for the founder. |
| D-2 | **v1 ships as an unsigned setup `.exe`** downloaded from Offcut's site (R2 free tier). First install shows SmartScreen "Windows protected your PC" → More info → Run anyway; the page shows this step. Microsoft Store (free, Microsoft-signed MSIX) is added **later**, with no change to the helper. Azure signing is closed to individuals in India; paid certificates are out (D-1). |
| D-3 | Code is **private**. |
| D-4 | Runs **only when needed**: the page starts it through an `offcut-helper://` link; it quits after 10 idle minutes; no Windows-startup entry. |
| D-5 | **No pairing step.** The helper answers only Offcut's origins (checked `Origin`) on `127.0.0.1` (checked `Host`). |
| D-6 | Quality: the **user picks 1080p or 720p**, H.264 + AAC, no re-encode; default 1080p, remembered. |
| D-7 | Over Offcut's source limit (45 min today): the **user picks a part** up to the limit (chapters or a start time); only that part is downloaded. The helper itself handles sources up to at least 3 h (Offcut will raise its cap to ~2.5–3 h). |
| D-8 | Captions: the helper fetches YouTube's English captions (per-word times). Offcut uses them when they pass its checks, else Groq. The checks and that use are Offcut-side work. |
| D-9 | **Smart download is in the contract from v1** (captions first, time-range downloads, audio-only). v1's Offcut fitting still sends the whole file. |
| D-10 | Install about 80 MB, everything included: yt-dlp + **Deno** (yt-dlp's recommended JS runtime) + an **LGPL** ffmpeg. |
| D-11 | **YouTube links only**: videos, Shorts, youtu.be. Refused with a clear message: playlists, live and upcoming, members-only, age-restricted, private, deleted. |
| D-12 | The downloaded file is **deleted after the page confirms it has it**, and leftovers are cleaned at start. |
| D-13 | Error reports: **code + versions only**, through Offcut's analytics; never the link, ID or title. |
| D-14 | Name: **Offcut Helper**. "YouTube" is never in the name or icon. |
| D-15 | Fresh-user test on a **Windows VM**. The founder frees ~30 GB first; VirtualBox is installed only on the founder's yes. |
| D-16 | Trial: I pick ~10 videos; a separate yt-dlp copy lives in the kit folder outside the repo, and the founder's own yt-dlp is untouched. |

## 3. Technical choices (mine; changeable by the trial)

- **Rust workspace** with three crates:
  - `helper-core`: probe, jobs, the yt-dlp driver, the error map, file checks.
  - `helper-server`: HTTP on `127.0.0.1` with Server-Sent Events for progress.
  - `helper-app`: the tray icon, single instance, protocol link, idle quit.
- **Port:** a fixed port plus two fallbacks; the page tries them in order.
- **Downloading:** yt-dlp is always run with a fixed argument list. The link is passed after `--`, so it can never act as an option. File names use job IDs, never titles.
- **Merge:** ffmpeg stream copy (`-c copy`, `+faststart`). The output is checked against Offcut's limits before it is served.
- **Updates:**
  - yt-dlp updates itself from its official GitHub release, checked against `SHA2-256SUMS`, at start and once a day.
  - The helper updates itself from an R2 manifest. Files a program downloads itself carry no browser download mark, so these updates show no SmartScreen.
- **Installer:** one `OffcutHelperSetup.exe`.
  - Per-user (`%LOCALAPPDATA%`), so no admin prompt and no wizard pages.
  - It registers `offcut-helper://`, adds an Uninstall entry, and writes publisher and version details.
  - The tool (Inno Setup or a Rust self-installer) is chosen in H13, and asked before installing.
- **CI:** private repo, Windows runner, lean. No real YouTube calls: tests use stored samples and a fake yt-dlp/YouTube.
- **Kit folder (outside the repo):** `C:/Users/Mayan/offcut-helper-kit/` holds the trial's yt-dlp copy, logs and temporary downloads. It is never staged.

## 4. The contract (outline; frozen in H2 after the trial)

1. **Version and discovery.** `GET /v1/hello` returns `{ app, version, api: 1, ytdlp, deno, ffmpeg }`. The ports, the `offcut-helper://start` link, and how long the page waits.
2. **Security.**
   - Only `127.0.0.1` is accepted.
   - The `Origin` allow-list is Offcut's production origin plus localhost dev origins.
   - `Host` is checked (against DNS rebinding), and a required custom header forces a CORS preflight.
   - Responses carry Chrome Local Network Access headers, and the page calls with `targetAddressSpace: "loopback"`.
3. **Probe.** `POST /v1/probe {url}` returns:
   - the ID, title, channel, duration, chapters and thumbnail URL;
   - the qualities offered (1080/720, with sizes);
   - the caption tracks (language; auto or creator);
   - a `fits` flag against the source limit the page passes in.
4. **Job.** `POST /v1/jobs {url, quality, ranges?, parts: video+audio | audio | captions}`. `GET /v1/jobs/{id}/events` streams `phase` (probe → download → merge → ready), `bytes`, `total`, `speed` and `eta`. `DELETE /v1/jobs/{id}` cancels.
5. **Results.**
   - `GET /v1/jobs/{id}/file` (MP4, supports Range requests).
   - `GET /v1/jobs/{id}/captions` (a normalised word list: text, start_ms, end_ms; source auto or creator).
   - `POST /v1/jobs/{id}/received` deletes the files.
6. **The output guarantee.**
   - MP4, H.264 (avc1) + AAC-LC, faststart, with the user's resolution.
   - Within Offcut's limits at the time: ≤ the source cap (2,700,000 ms today, passed by the page), long side ≤ 3840, ≤ 60 fps.
   - No re-encode, and the title is never stored.
7. **The error list**, each with a code, a user message and a suggested action: `link_not_supported`, `playlist`, `private`, `age_restricted`, `members_only`, `unavailable` (deleted or region), `live`, `upcoming`, `too_long_pick_part`, `no_network`, `bot_check`, `needs_update` (updating now), `disk_full`, `cancelled`, `helper_busy`, `internal`.
8. **Change rules.** v1 changes only by adding fields. A breaking change is `/v2`, and the page supports both for one release.

## 5. Prompts (~17 for the helper + 3–5 for the Offcut fitting)

| Phase | Prompt | Content |
|---|---|---|
| 0 Contract | H0 | This plan, repo, changelog (this commit) |
| | H1 | Trial: ~10 videos (long podcasts, 4K, a Short, and failure cases). Measures formats, sizes, speeds, captions (json3), part downloads, error texts → `docs/trial.md` |
| | H2 | Contract v1 frozen (`docs/contract.md`) + JSON schemas + the fake helper's behaviour |
| 1 Skeleton | H3 | Workspace, `/v1/hello`, origin/host/header checks, ports |
| | H4 | Tray, single instance, `offcut-helper://` launch, idle quit |
| | H5 | Security tests (other origins, rebinding, argument injection, path traversal) |
| 2 Downloads | H6 | Probe + the error map (from H1's real error texts) |
| | H7 | Job: 1080/720 format choice, progress events, cancel, resume, disk-space check |
| | H8 | Merge, output check against limits, file serving, delete after handoff, start cleanup |
| | H9 | Parts and time ranges (≤ limit window from chapters or a start; smart-download sections) |
| | H10 | Captions → the contract's word list |
| 3 Tools | H11 | Bundle layout (yt-dlp, Deno, LGPL ffmpeg, licences), verified yt-dlp updates, helper self-update manifest |
| | H12 | Test page that mimics Offcut's drop zone (paste → File → `onFile` stand-in) + the fake YouTube for CI |
| 4 Installer | H13 | Setup exe (per-user, protocol link, uninstall, version info, upgrade in place) |
| | H14 | R2 hosting layout, the page's install guide (SmartScreen picture), the Defender false-positive submission |
| 5 Release | H15 | CI (Windows, lean, fake YouTube) |
| | H16 | VM fresh-user test, the real 10-video run, release v0.1 (the founder uploads) |
| 6 Fitting | F1–F5 | Inside a normal Offcut version, behind a new off-by-default flag: link box, client, install card, part picker, one browser test with the fake helper |
| Later | — | Microsoft Store (MSIX); captions as Offcut's transcript; 3-hour sources; Mac ($99/yr Apple) |

## 6. "Done" before fitting into Offcut

On a fresh Windows 11 VM:

1. Download the setup from R2 → Run anyway → installed in seconds, with no admin prompt.
2. On the test page, a link opens the helper by itself.
3. For each trial video, the page receives a `File` that passes Offcut's input limits, in both 1080p and 720p. A video over the limit works through a chosen part.
4. Every failure case shows its contract message.
5. Cancel works, and the file is gone after handoff.
6. yt-dlp updates itself, and uninstall leaves nothing behind.
7. CI is green, with no real YouTube calls.
8. The contract doc is frozen and the page-side client (for F1–F5) is written against it.

## 7. Known limits of v1

- SmartScreen warns once on install (D-2).
- PCs with Smart App Control on can't run it until the Store version exists.
- Brave needs localhost access allowed in its settings.
- A bot-check from YouTube can't be solved by us: the message is "try again later / turn off VPN".
- Chrome cookies can't be read on Windows, so age-restricted and members-only videos stay refused.
