# Offcut Helper — plan v2 (2026-12-16)

Plan v1 (`00b0412`) was audited by an independent session the same day: `docs/audit-2026-12-16.md`. This version takes in its findings and the founder's answers. Finding IDs in brackets (B-1, A-2 …) point into that report.

The audit's claims about Offcut's code were re-checked and hold. Its claims about yt-dlp, Windows and browsers come from the web; **the two trials (H1, H1b) measure them before any code relies on them.**

## 1. What we are building

A small Windows program. The Offcut page starts it when needed. It downloads a YouTube video **on the user's own connection**, joins video and sound into one MP4, and hands the file to the page. The page stores it in the browser's private storage and gives it to Offcut's `DropZone` `onFile(file: File)`, exactly as a dropped file. It can also fetch YouTube's captions, and (if the trial proves a fast way) download only chosen time ranges, for Offcut's later long-podcast work.

## 2. Decisions (founder, 2026-12-16)

| # | Decision |
|---|---|
| D-1 | **Zero fees** for users and for the founder. |
| D-2 | **v1 ships as an unsigned setup `.exe`** from Offcut's site (R2 free tier). First install: SmartScreen "More info → Run anyway"; the page shows the steps. The Microsoft Store version is **the next job after v0.1**. It is not "no change": the Store build switches the helper's own updating off and uses a read-only layout, so the update code is built with that switch from the start [C-1]. |
| D-3 | Code is **private**. |
| D-4 | Runs **only when needed**: started by `offcut-helper://start`; quits after 10 idle minutes; no Windows-startup entry. |
| D-5 | **No pairing step.** Only Offcut's origin (checked `Origin`) on `127.0.0.1` (checked `Host`). |
| D-6 | The **user picks 1080p or 720p**; default 1080p; the page remembers it. |
| D-7 | Over Offcut's source limit: the **user picks a part** up to the limit. The part is fetched by the fast method the trial proves. **If there is none: the whole video is downloaded at 720p and cut on the PC** [B-1]. The helper's own hard cap is 4 hours. |
| D-8 | Captions: the helper fetches YouTube's original English captions **when available**. Per-word times are unverified until H1 [B-5]. Offcut's use of them is later Offcut work. |
| D-9 | Smart download stays in the contract. Time-range sections answer `not_supported` until a fast method is proven [B-1]. |
| D-10 | Install about **75 MB** with a small join-only LGPL ffmpeg; about 120 MB if that build is not practical (accepted) [C-3]. yt-dlp + Deno included. |
| D-11 | **YouTube links only.** Refused with clear messages: playlists, live and upcoming, members-only, age-restricted, private, deleted. |
| D-12 | The helper **deletes its copy** when the page confirms receipt; leftovers are cleaned at start. |
| D-13 | Error reports: **code + versions + phase only**; never the link, ID or title; the helper's logs hold none either. |
| D-14 | Name: **Offcut Helper**. Never "YouTube" in the name or icon. |
| D-15 | Fresh-user tests: first a **new Windows user** on this PC with a non-English name (asked before creating). The **VM** (Windows 11 with Smart App Control, Windows 10) once, in H17, after the founder frees ~30 GB and says yes to VirtualBox. |
| D-16 | Trial videos are picked by Claude; a separate yt-dlp copy lives in the kit; the founder's own yt-dlp is untouched. |
| D-17 | **Offcut's security header may allow `http://127.0.0.1` on the helper's three ports** (founder's yes). It changes for every visitor, and one protected build check changes with it: fitting prompt F0 [A-1]. |
| D-18 | **The page keeps a link video in the browser's private storage (OPFS) until the user starts another video** (founder's yes). A reload continues by itself. This changes Offcut's "never in a store" rule for link videos only [A-2]. |
| D-19 | PCs with **Smart App Control** on can't run the unsigned helper. The page says "Windows blocks this app; drop the video file instead" [C-1]. |
| D-20 | **yt-dlp updates are automatic**: the newest official release, checked against yt-dlp's own signature. The founder's signed list can pin or block a version [E-1]. |
| D-21 | **Dodo Payments is not asked** [G-1]. If Dodo objects later, the feature is dropped or reworked. The founder accepts the risk. |
| D-22 | **Speakers:** the link box launches with Offcut as it is. The founder judges today's framing fine for multi-camera podcasts (the speaker is shown; an unclear shot is shown whole over a blurred background). Tuning for podcasts is later Offcut work. |
| D-23 | **Legal:** unchanged. Any link, offered everywhere [G-3]. |

## 3. Technical choices

### The link and yt-dlp
- **The user's text never reaches yt-dlp.** The helper parses the link, accepts only YouTube's hosts, takes the 11-character video ID, and builds `https://www.youtube.com/watch?v=<ID>` itself [B-3].
- **Fixed flags on every run:** ignore the user's config, no plugin folders, the helper's own cache folder, Deno's cache (`DENO_DIR`) inside the helper's data folder, no playlist, the bundled Deno named as the JS runtime [B-3].
- **Format choice** [B-2]:
  - a codec **filter** (H.264 video, AAC sound) with the language rule left first, so the original voice wins over an auto-dub; the exact string is fixed by H1 on a dubbed video;
  - fallback order: H.264 at the chosen height → H.264 one step lower → AV1 in MP4 only if the page's `accept` list names it → `no_supported_format`.
- **One metadata fetch per video:** the probe's result is cached for the job [B-6].
- **Bot check:** one automatic retry after a pause, then the message. No cookies, no token plugin.
- **Resume:** run yt-dlp again in the same job folder (fresh links, the `.part` file kept). Sleep can't be prevented, so resume is required [B-4].

### The file
- **Merge:** ffmpeg stream copy to a normal (not fragmented) MP4. **No `faststart`**: Offcut reads by random access, so it would only cost a second rewrite [A-7].
- **Every output is judged by Offcut's own `route_probe`**, run from a small tool in the kit; never by a rewritten copy of the rules [H-2].
- **Hard caps inside the helper**, whatever the page sends: one job at a time; 4 hours; free disk of at least 2.2 × the expected size before starting [E-2].
- **Job IDs** are 128 random bits; file paths are built from the ID only.

### The page ↔ helper connection
- **Ordinary CORS only**: the exact allowed origin, never `*`; a custom header on every call. There are no special Chrome headers, and `targetAddressSpace` is not needed [D-1].
- **`Origin` is required on every call**, `GET` included. Localhost dev origins are accepted in debug builds only [E-2].
- **Progress is read with `fetch` and a stream reader**, not `EventSource` (which can't send the custom header) [D-1].
- **Starting the helper** [D-2 of the audit]: on the user's click the page tries all three ports at once → if none answers, opens `offcut-helper://start` once → polls every 500 ms (15 s to start with; H1b measures) → then shows the install card with "I installed it, try again". The handler accepts exactly `offcut-helper://start`.
- **The page asks the browser's permission state first** (`loopback-network`) to tell "not allowed" from "not running", and shows one of three cards: allow access, install, blocked by Windows.
- Browsers that matter: Chrome, Edge and other Chromium desktop browsers (Offcut supports no others).

### Updates and releases [E-1, F-2]
- **A signed manifest.** An ed25519 (minisign) public key is built into the helper. The founder signs the manifest on their own PC; the private key never goes to R2, GitHub or CI.
- The manifest carries, per file: version, size, SHA-256; plus a lowest allowed version and a list of blocked versions. The helper refuses a lower version number. A bad release is withdrawn by publishing a higher one.
- **yt-dlp:** the helper downloads it itself (never `yt-dlp -U`) and checks yt-dlp's published signature with yt-dlp's public key built in. Deno is pinned in the manifest.
- **Releases are built locally** by one script from a clean checkout; each new setup and helper file is sent to Microsoft's free antivirus review.
- **Finding out that YouTube broke something:** the page's error-code event (D-13), and a weekly real download on the founder's PC by one command (never in CI).

### The program
- **Rust workspace**: `helper-core` (probe, jobs, yt-dlp driver, error map), `helper-server` (HTTP on `127.0.0.1`), `helper-app` (tray, single instance, link handler, idle quit).
- Built with the C runtime linked in, so a clean PC needs nothing extra [C-4].
- **"Idle"** means: no job, no open progress stream, no file waiting to be collected.
- The tray icon is hidden by default on Windows 11, so **the page shows all status**; the tray has a plain-text, keyboard-reachable menu with "Copy details" (versions, Windows build, last error codes; no links or titles).
- **Installer:** Inno Setup (free; asked before installing). Per-user, no admin prompt; registers the link handler; closes a running helper on upgrade and never upgrades during a job; uninstall removes the caches.
- x64 only (runs on Windows 11 ARM by emulation). Windows 10 and 11.
- **CI:** from H3. Windows runner, cache on, one push per batch, no real YouTube calls (a fake yt-dlp and stored samples).
- **Kit (outside the repo):** `C:/Users/Mayan/offcut-helper-kit/`.

## 4. The contract (outline; frozen in H2 after the trials)

1. **Discovery.** `GET /v1/hello` → `{ app, version, api: 1, api_minor, features[], caps: { max_duration_ms, max_bytes }, ytdlp, deno, ffmpeg }`. Three fixed ports. `POST /v1/update` asks the helper to update itself now. The page keeps a "lowest helper version I need" number.
2. **Security.** As §3: `127.0.0.1` only; `Origin` required and matched; `Host` matched; the custom header; ordinary CORS.
3. **Probe.** `POST /v1/probe { url }` → ID, title, channel, duration, chapters, heights offered with sizes and codecs, audio languages with the original marked, caption tracks, and the thumbnail as a helper path (the page shows it as a `blob:` image; an outside image URL is blocked by Offcut's header). **The page decides whether the video fits**, so raising Offcut's limit needs no helper change.
4. **Job.** `POST /v1/jobs { probe_id, height, accept: ["avc1", …], audio_language?, ranges?, parts, max_duration_ms }`. `GET /v1/jobs/{id}` and `GET /v1/jobs` give the state (to re-attach after a reload). `GET /v1/jobs/{id}/events` streams `phase`, `bytes`, `total`, `speed`, `eta`. `DELETE` cancels.
5. **Results.**
   - `GET …/file`: `Content-Length`, Range support, a checksum.
   - `GET …/captions` → `{ language, kind: auto | creator, word_timed, words[], lines[] }`.
   - `GET …/thumbnail`.
   - `POST …/received` deletes the helper's copy.
   - `POST …/release` is reserved for a later design where Offcut reads straight from the helper.
6. **Output.** A normal MP4; the codec is one the page listed; one audio track (the original language); no re-encode; the title is never stored.
7. **Errors**, each with a code, a user message and an action:
   - the link: `link_not_supported`, `playlist`;
   - the video: `private`, `age_restricted`, `members_only`, `unavailable`, `geo_blocked`, `drm`, `live`, `upcoming`, `too_long_pick_part`, `no_supported_format`;
   - YouTube and the network: `no_network`, `bot_check`, `rate_limited`, `extract_failed`;
   - the helper: `needs_update`, `helper_outdated`, `tool_blocked` (antivirus or Windows stopped a tool), `merge_failed`, `disk_full`, `helper_busy`, `not_supported`, `captions_unavailable`, `cancelled`, `internal`.
   - Page-only states: permission denied, not installed, blocked by Windows.
8. **Change rules.** v1 changes only by adding fields (`api_minor`, `features`). A breaking change is `/v2`.

## 5. Prompts

### Helper (21 to write)

| Phase | Prompt | Content |
|---|---|---|
| 0 | H0, H0b | Plan v1; this plan v2 (done) |
| | H1 | **Trial A, yt-dlp on this PC.** Most cases by listing formats only. Four real downloads, one on disk at a time: a 45-minute 1080p; a 3-hour podcast at 720p; a 60 fps video; a video with dubbed audio. Measures: the format string and its fallback; speeds; three ways to fetch a part (yt-dlp's sections with HLS formats, the helper's own fragment-range download, whole-then-cut); a captions sample; the refusal cases' error signals; yt-dlp's start time; the signature files. Every output judged by Offcut's `route_probe`. |
| | H1b | **Trial B, Windows and the browser**, with a bare unsigned test program and a stub server (no YouTube): SmartScreen and Defender on a new Windows user; the link launch; Chrome's and Edge's device-access prompt from a public HTTPS test page (where it is hosted is asked first); a 4 GB dummy file streamed into OPFS, with disk peaks; cold-start time. |
| | H2 | Contract v1 frozen: schemas, the fake helper's behaviour, the fake yt-dlp's behaviour. |
| 1 | H3 | Workspace, `hello`, the Origin/Host/header checks with their tests, ports, the fake yt-dlp, the lean CI workflow. |
| | H4 | Test page: paste, progress, stream into OPFS, an `onFile` stand-in. |
| | H5 | Tray, single instance, the exact link handler, the idle rules. |
| 2 | H6 | Probe and the error map (from H1's real signals), cached for the job. |
| | H7a | Job: format, audio language, fallback, progress. |
| | H7b | Cancel, resume, sleep, disk checks, hard caps. |
| | H8 | Merge, serving with ranges, `received`, start cleanup. |
| | H9a | A part of a long video, by the method H1 proved (else whole at 720p, then cut: D-7). |
| | H9b | Smart sections, only if H1 proved a fast range method; else `not_supported`. |
| | H10 | Captions → the contract's word list. |
| | H11 | Security pass over all endpoints. |
| 3 | H12 | Bundle layout, the small ffmpeg, licence texts and notices (yt-dlp's exe is GPLv3 as a whole; the ffmpeg build is LGPL v3; Deno is MIT) [G-2]. |
| 4 | H13 | Installer: per-user, link handler, uninstall with cache cleanup, upgrade while running. |
| | H14 | Signed manifest, the helper's own update, verified and pinned yt-dlp and Deno, withdrawing a bad release, the Store switch. |
| | H15 | Logs with no links or titles, "Copy details". |
| 5 | H16 | R2 layout, the local release script and checklist (build, sign, upload, antivirus submission). |
| | H17 | Fresh-machine tests (the VM: Windows 11 with Smart App Control, Windows 10), the 3-hour run, release v0.1. |

### Offcut fitting (7, inside a normal Offcut version, behind a new off-by-default flag)

| Prompt | Content |
|---|---|
| F0 | The security header and its build check and tests (D-17); the privacy-policy paragraph. |
| F1 | Client: permission state, three ports at once, launch, poll, version check. |
| F2 | Link box. Offcut's own checks (signed in, cloud available, room on the disk, the month's allowance) run **before** the download starts [A-4]. |
| F3 | The video kept in OPFS (D-18); supplied again by itself when Offcut asks for the file; the free-space sum. |
| F4 | Cards: install with the SmartScreen steps, allow access, blocked by Windows (D-19). |
| F5 | Part picker. |
| F6 | Error-code analytics; one browser test with the fake helper **under the production headers**. |

**Total: about 28 prompts.** Later: the Microsoft Store version (next after v0.1), captions as Offcut's transcript, 3-hour sources in Offcut (which also needs Offcut's 400,000-samples-per-track cap raised [A-5]), Mac.

## 6. "Done" before fitting into Offcut

Each line is a measured check, on a new Windows user and then on the VM (Windows 11 and Windows 10), in Chrome and Edge:

1. Setup from R2 → Run anyway → installed with no admin prompt; the time from the click on the test page to a running helper is recorded.
2. Each trial video arrives as a `File` that Offcut's `route_probe` accepts, at 1080p and at 720p, with the original voice.
3. One 3-hour source end to end; the disk peak is at most 2.2 × the file.
4. A video over the limit works through a chosen part.
5. Every refusal case shows its contract message.
6. Cancel works; a download resumes after sleep and after a network drop; the helper's copy is gone after `received`.
7. yt-dlp updates itself with its signature checked; the helper updates itself from a signed manifest; a withdrawn release is refused.
8. Uninstall while running leaves nothing behind.
9. A Windows user name with non-English letters works.
10. On a PC with Smart App Control on, the page shows the "blocked by Windows" card.
11. CI is green with no real YouTube calls; the contract is frozen.

## 7. Known limits of v1

- SmartScreen warns once on install; Chrome asks once for access to apps on this device.
- PCs with Smart App Control on can't use the link box until the Store version (D-19).
- Antivirus can stop yt-dlp on some PCs: the user sees `tool_blocked`'s message.
- A bot check from YouTube can't be solved by us; age-restricted and members-only videos stay refused.
- Another program on the same PC could take the helper's port and pose as it. A built-in key can't stop local malware; the helper promises protection from **other websites**, not from programs already on the PC [E-2].
- Part and range cuts land on a keyframe or fragment edge (a few seconds), never on an exact frame.
- If no fast part method exists, a part of a long video costs the whole download at 720p (D-7).
