# Offcut Helper — plan v3 (2026-12-16)

- **v1** (`00b0412`) was audited by an independent session the same day: `docs/audit-2026-12-16.md`.
- **v2** (`39d2841`) took in the audit's findings and the founder's answers. Finding IDs in brackets (B-1, A-2 …) point into that report.
- **v3** (this file) takes in the founder's brainstorm of the evening of 2026-12-16 (decisions D-24 to D-35) and the captions check run during it (changelog Entry 3). **The founder locked this plan on 2026-12-16.**

The audit's claims about Offcut's code were re-checked and hold. Its claims about yt-dlp, Windows and browsers came from the web, so two trials measured them before any code relies on them. **Both are done and their results are written into this plan:** Trial A (H1), `docs/trials/h1-ytdlp.md`; Trial B (H1b), `docs/trials/h1b-windows-browser.md`. Next: H2, the contract.

## 1. What we are building

A small Windows program. The Offcut page starts it when needed. From a pasted YouTube link it gives the page, on the user's own connection:

1. **within seconds:** the video's details, YouTube's own captions (with measurements of their quality) and small still frames;
2. **meanwhile:** the video itself, video and sound joined into one MP4, which the page stores in the browser's private storage and gives to Offcut's `DropZone` `onFile(file: File)`, exactly as a dropped file.

The order matters: Offcut's coming page, **Link to Shorts** (§8), shows the list of moments found from the captions while the video is still downloading.

If the trial proves a fast way, the helper can also download only chosen time ranges.

## 2. Decisions (founder, 2026-12-16)

| # | Decision |
|---|---|
| D-1 | **Zero fees** for users and for the founder. |
| D-2 | **v1 ships as an unsigned setup `.exe`** from Offcut's site (R2 free tier). First install takes three clicks beyond a normal download (H1b): keep the file when the browser warns, then SmartScreen's "More info" and "Run anyway"; the page shows the steps for each browser. The Microsoft Store version is **the next job after v0.1**. It is not "no change": the Store build switches the helper's own updating off and uses a read-only layout, so the update code is built with that switch from the start [C-1]. |
| D-3 | Code is **private**. |
| D-4 | Runs **only when needed**: started by `offcut-helper://start`; quits after 10 idle minutes; no Windows-startup entry. |
| D-5 | **No pairing step.** Only Offcut's origin (checked `Origin`) on `127.0.0.1` (checked `Host`). |
| D-6 | The **user picks 1080p or 720p**; default 1080p; the page remembers it. |
| D-7 | Over the page's source limit (D-29), the **user picks a part** up to the limit. **H1 proved a fast method** (the helper's own range fetch: 44 minutes out of 3 h 19 min in 36 s), so the part comes at the user's chosen height. Only for a video whose files have no index: the whole video at 720p, then cut on the PC [B-1]. The helper's own hard cap is 4 hours. |
| D-8 | *(revised in v3)* Captions are **a first result, not an extra**: the helper fetches YouTube's original-language captions straight after the probe, before and without a download job (D-25, D-27, D-28). |
| D-9 | Smart download stays in the contract, and **H1 proved its method** (the same range fetch, several ranges in one job): it is built in H9b. A video without an index answers `not_supported` for ranges [B-1]. |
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
| D-24 | **Offcut gets a new page, "Link to Shorts"**, as its own Offcut version **right after V6.7, before layers** (layers, chat, brand and mask each move one step later). The fitting prompts F0–F6 become part of that version's plan, written in Offcut's docs when it starts. This project still never touches Offcut's code. |
| D-25 | **Picks first.** After the paste the user sees, within about a minute, the list of moments found from YouTube's captions; the video downloads meanwhile. So captions and stills come from the probe, and the download job runs beside them. |
| D-26 | **Moment cards carry a still frame** from that point of the video: YouTube's small "storyboard" images, served by the helper. H1 measures their size and whether every video has them. |
| D-27 | **How YouTube's captions are used** (Offcut's side; the helper supplies the measurements): a filter judges the track. **Passes: no cloud transcription at all.** Fails: the moment list still comes from YouTube's captions, and only the moments the user ticks are transcribed by Offcut. No captions at all: Offcut transcribes after the download, as today. The filter's pass mark is set from H1's measurements. |
| D-28 | **One caption track per video**: the original-language automatic track (`en-orig`); if there is none, the creator's own track. Never two in one run: a second track got "too many requests" on 5 of 11 runs (Entry 3). |
| D-29 | **Length:** Link to Shorts accepts videos up to **2.5 hours** at launch (Offcut's limit today is 45 minutes). Longer: the user picks a part (D-7). **Dropped files stay at 45 minutes** and are raised in a follow-up. The page decides the limit; the helper's cap stays 4 hours. |
| D-30 | **Languages:** English at launch. Hindi and Hinglish are planned for later, with Offcut's own transcription: YouTube writes them wholly in Devanagari, English words included (Entry 3). The captions call takes a language, so that step needs no helper change. |
| D-31 | **The list shows all moments found, up to 30, best first.** Only ticked moments are made into shorts. |
| D-32 | **"Find a moment about …"**: a text box in the page's first version; each request is one more AI plan call, a few per episode. It folds into the chat editor later. Offcut's side only. |
| D-33 | **Allowance (Offcut's side):** the $15 plan gives **50 hours of video a month**, counted when the moment list is made; the same link in the same month is not counted twice. The Free plan gets 1 video a month, as on today's long page. |
| D-34 | **Later list:** several links in a queue. In v1 a second job answers `helper_busy`; the contract leaves room for a queue as a new feature name. |
| D-35 | **Page name:** "Link to Shorts". The box inside says "Paste a YouTube link" (describing what it works with is allowed; D-14 stands for the helper). |

## 3. Technical choices

### The link and yt-dlp
- **The user's text never reaches yt-dlp.** The helper parses the link, accepts only YouTube's hosts, takes the 11-character video ID, and builds `https://www.youtube.com/watch?v=<ID>` itself [B-3].
- **Fixed flags on every run:** ignore the user's config, no plugin folders, the helper's own cache folder, Deno's cache (`DENO_DIR`) inside the helper's data folder, no playlist, the bundled Deno named as the JS runtime [B-3].
- **Format choice** [B-2]:
  - a codec **filter** (H.264 video, AAC sound) with the language rule left first, so the original voice wins over an auto-dub. Fixed by H1 (10 of 10 videos, 6 of 6 dubbed): `bv[vcodec^=avc1][height<=H][protocol=https]+ba[acodec^=mp4a][protocol=https]`, `H` being 1080 or 720;
  - fallback order: H.264 at the chosen height → H.264 one step lower → AV1 in MP4 only if the page's `accept` list names it → `no_supported_format`.
- **One yt-dlp call per video** (its start alone costs 3.5 to 4 s; H1): the details. Their result is cached, and the helper itself fetches the captions, the stills and any byte ranges from the links inside [B-6]. Age-restricted and live videos are refused from the details' fields as well as from error texts.
- **Bot check:** one automatic retry after a pause, then the message. No cookies, no token plugin.
- **Resume:** run yt-dlp again in the same job folder (fresh links, the `.part` file kept). Sleep can't be prevented, so resume is required [B-4].

### Captions and stills (new in v3)
- **Before the download, beside it.** The page asks for the probe, then at once for the captions, the stills and the download job. Captions and stills never wait for the job.
- **One track** (D-28): `en-orig`, else the creator's `en`. Measured: each word of an automatic track carries its own start time; a creator track is timed by line only (about 7 words a line).
- **The helper measures, Offcut judges.** With the words the helper returns: the kind (automatic or creator), whether words are timed, sentence ends per 100 words, the count of speaker-change marks, the span covered, the longest gap. Offcut's filter (D-27) reads these; the pass mark is Offcut's.
- **Cleaning, fixed in the contract:**
  - bracket tags such as `[music]` are dropped from the words and counted;
  - YouTube's `>>` becomes a `speaker_change` mark on the next word;
  - a word's time never goes back (7 cases in one measured episode): it is held at the previous word's time;
  - an automatic word's end time is the next word's start.
- **Stills** (D-26): YouTube's storyboard images are small frames tiled on sheets. The helper serves the sheets and their grid (columns, rows, tile size, time per tile); the page cuts the tile for a moment's time and shows it as a `blob:` image. Sizes and availability: H1.
- **Too many requests:** one retry after a pause, then `rate_limited`; the page goes on without captions (D-27's last case).

### The file
- **Merge:** the helper's own ffmpeg stream copy to a normal (not fragmented) MP4. **No `faststart`**: Offcut reads by random access, so it would only cost a second rewrite [A-7]. yt-dlp is never asked to merge (its own merge adds `faststart`; H1).
- **A part or a range** (H1's method): read the index at the start of YouTube's video and sound files, fetch only the fragments that cover the wanted time in pieces of at most 10 MB, copy each stream once so its clock starts at zero, then join with the sound trimmed to the picture's first frame. The cut lands on a fragment edge (about 5 s).
- **Every output is judged by Offcut's own `route_probe`**, run from a small tool in the kit; never by a rewritten copy of the rules [H-2].
- **Hard caps inside the helper**, whatever the page sends: one job at a time; 4 hours; free disk of at least 2.2 × the expected size before starting [E-2].
- **Job IDs** are 128 random bits; file paths are built from the ID only.

### The page ↔ helper connection
- **Ordinary CORS only**: the exact allowed origin, never `*`; a custom header on every call. The browsers ask for no special headers (H1b). **Every call sets `targetAddressSpace: "loopback"`**, and the page tries once more after the permission prompt: in Chrome the first plain call failed although "Allow" was clicked (H1b; this replaces the audit's "not needed" [D-1]).
- **`Origin` is required on every call**, `GET` included. Localhost dev origins are accepted in debug builds only [E-2].
- **Progress is read with `fetch` and a stream reader**, not `EventSource` (which can't send the custom header) [D-1].
- **Starting the helper** [D-2 of the audit]: on the user's click the page tries all three ports at once → if none answers, opens `offcut-helper://start` once → polls every 500 ms for at least 60 s (in H1b the person's click on the browser's "Open" box took 5 to 12 s; the program itself was ready in about 1 s) → then shows the install card with "I installed it, try again". The handler accepts exactly `offcut-helper://start`. The link is registered by the installer only, never at start (it cost about 1 s in H1b).
- **The page asks the browser's permission state first** (`loopback-network`; `prompt` before the first call in Chrome 159 and Edge 159) to tell "not allowed" from "not running", and shows one of three cards: allow access, install, blocked by Windows.
- Browsers that matter: Chrome, Edge and other Chromium desktop browsers (Offcut supports no others).

### Updates and releases [E-1, F-2]
- **A signed manifest.** An ed25519 (minisign) public key is built into the helper. The founder signs the manifest on their own PC; the private key never goes to R2, GitHub or CI.
- The manifest carries, per file: version, size, SHA-256; plus a lowest allowed version and a list of blocked versions. The helper refuses a lower version number. A bad release is withdrawn by publishing a higher one.
- **yt-dlp:** the helper downloads it itself (never `yt-dlp -U`) and checks yt-dlp's published signature with yt-dlp's public key built in. Deno is pinned in the manifest.
- **Releases are built locally** by one script from a clean checkout; each new setup and helper file is sent to Microsoft's free antivirus review.
- **Finding out that YouTube broke something:** the page's error-code event (D-13), and a weekly real download on the founder's PC by one command (never in CI).

### The program
- **Rust workspace**: `helper-core` (probe, captions, stills, jobs, yt-dlp driver, error map), `helper-server` (HTTP on `127.0.0.1`), `helper-app` (tray, single instance, link handler, idle quit).
- Built with the C runtime linked in, so a clean PC needs nothing extra [C-4].
- **"Idle"** means: no job, no open progress stream, no file waiting to be collected.
- The tray icon is hidden by default on Windows 11, so **the page shows all status**; the tray has a plain-text, keyboard-reachable menu with "Copy details" (versions, Windows build, last error codes; no links or titles).
- **Installer:** Inno Setup (free; asked before installing). Per-user, no admin prompt; registers the link handler; closes a running helper on upgrade and never upgrades during a job; uninstall removes the caches.
- x64 only (runs on Windows 11 ARM by emulation). Windows 10 and 11.
- **CI:** from H3. Windows runner, cache on, one push per batch, no real YouTube calls (a fake yt-dlp and stored samples).
- **Kit (outside the repo):** `C:/Users/Mayan/offcut-helper-kit/`.

## 4. The contract (outline; frozen in H2 after the trials)

1. **Discovery.** `GET /v1/hello` → `{ app, version, api: 1, api_minor, features[], caps: { max_duration_ms, max_bytes }, free_bytes, ytdlp, deno, ffmpeg }`. `free_bytes` is the real free space of the disk that holds the user's profile: the browser's own figure is made up ("used + 10 GiB"; H1b), so the page's room check reads this one. Three fixed ports. `POST /v1/update` asks the helper to update itself now. The page keeps a "lowest helper version I need" number.
2. **Security.** As §3: `127.0.0.1` only; `Origin` required and matched; `Host` matched; the custom header; ordinary CORS.
3. **Probe.** `POST /v1/probe { url }` → a probe ID, the video ID, title, channel, duration, chapters, heights offered with sizes and codecs, audio languages with the original marked, caption tracks, whether stills exist, and the thumbnail as a helper path (the page shows it as a `blob:` image; an outside image URL is blocked by Offcut's header). **The page decides whether the video fits**, so raising Offcut's limit needs no helper change.
4. **Captions and stills, from the probe** (no job needed):
   - `GET /v1/probes/{id}/captions?language=en` → `{ language, kind: auto | creator, word_timed, sentence_ends_per_100_words, speaker_marks, tags_dropped, covers_ms, longest_gap_ms, words: [{ text, start_ms, end_ms, speaker_change? }], lines: [{ text, start_ms, end_ms }] }`. Creator captions fill `lines` only.
   - `GET /v1/probes/{id}/stills` → the sheets' grid; `GET /v1/probes/{id}/stills/{n}` → one sheet image.
5. **Job.** `POST /v1/jobs { probe_id, height, accept: ["avc1", …], audio_language?, ranges?, parts, max_duration_ms }`. `GET /v1/jobs/{id}` and `GET /v1/jobs` give the state (to re-attach after a reload). `GET /v1/jobs/{id}/events` streams `phase`, `bytes`, `total`, `speed`, `eta`. `DELETE` cancels. A second job while one runs: `helper_busy` (D-34).
6. **Results.**
   - `GET …/file`: `Content-Length`, Range support, a checksum.
   - `GET …/thumbnail`.
   - `POST …/received` deletes the helper's copy.
   - `POST …/release` is reserved for a later design where Offcut reads straight from the helper.
7. **Output.** A normal MP4; the codec is one the page listed; one audio track (the original language); no re-encode; the title is never stored.
8. **Errors**, each with a code, a user message and an action:
   - the link: `link_not_supported`, `playlist`;
   - the video: `private`, `age_restricted`, `members_only`, `unavailable`, `geo_blocked`, `drm`, `live`, `upcoming`, `too_long_pick_part`, `no_supported_format`;
   - YouTube and the network: `no_network`, `bot_check`, `rate_limited`, `extract_failed`;
   - the helper: `needs_update`, `helper_outdated`, `tool_blocked` (antivirus or Windows stopped a tool), `merge_failed`, `disk_full`, `helper_busy`, `not_supported`, `captions_unavailable`, `stills_unavailable`, `cancelled`, `internal`.
   - Page-only states: permission denied, not installed, blocked by Windows.
9. **Change rules.** v1 changes only by adding fields (`api_minor`, `features`). A breaking change is `/v2`.

## 5. Prompts

### Helper (21 to write)

| Phase | Prompt | Content |
|---|---|---|
| 0 | H0, H0b, H0c | Plan v1; plan v2; this plan v3 (done) |
| | H1 | **Trial A, yt-dlp on this PC: done**, report in `docs/trials/h1-ytdlp.md`. Measured: the format string; four real downloads judged by Offcut's `route_probe`; speeds; three ways to fetch a part; the refusal signals; yt-dlp's start time; the signature files; the storyboard images; the time to captions; automatic words against a creator's captions. |
| | H1b | **Trial B, Windows and the browser: done**, report in `docs/trials/h1b-windows-browser.md`. Run in the founder's own account (the new-user test moved to H13 by the founder's decision), Chrome 159 and Edge 159: the download and SmartScreen warnings, the device-access prompt, the link launch, 4.4 GB into OPFS with disk peaks, the start time. Sources: `trials/h1b/`. |
| | H2 | Contract v1 frozen: schemas, the fake helper's behaviour, the fake yt-dlp's behaviour. |
| 1 | H3 | Workspace, `hello`, the Origin/Host/header checks with their tests, ports, the fake yt-dlp, the lean CI workflow. |
| | H4 | Test page in the order of D-25: paste → details, captions and stills appear → progress → stream into OPFS → an `onFile` stand-in. |
| | H5 | Tray, single instance, the exact link handler (registered by the installer, H13; a developer switch registers it before then), the idle rules. |
| 2 | H6 | Probe and the error map (from H1's real signals), cached. |
| | H6b | Captions from the probe → the contract's word list, its measurements and its cleaning rules (was H10). |
| | H6c | Stills from the probe: the sheets and their grid. |
| | H7a | Job: format, audio language, fallback, progress; runs beside captions and stills. |
| | H7b | Cancel, resume, sleep, disk checks, hard caps. |
| | H8 | Merge, serving with ranges, `received`, start cleanup. |
| | H9a | A part of a long video by the helper's own range fetch (H1's method), at the chosen height; whole at 720p then cut only for a file without an index (D-7). |
| | H9b | Smart sections: several ranges in one job, by the same range fetch (D-9). |
| | H11 | Security pass over all endpoints. |
| 3 | H12 | Bundle layout, the small ffmpeg, licence texts and notices (yt-dlp's exe is GPLv3 as a whole; the ffmpeg build is LGPL v3; Deno is MIT) [G-2]. |
| 4 | H13 | Installer: per-user, link handler, uninstall with cache cleanup, upgrade while running. The new Windows user with a non-English name is tested here (moved from H1b). |
| | H14 | Signed manifest, the helper's own update, verified and pinned yt-dlp and Deno, withdrawing a bad release, the Store switch. |
| | H15 | Logs with no links or titles, "Copy details". |
| 5 | H16 | R2 layout, the local release script and checklist (build, sign, upload, antivirus submission). |
| | H17 | Fresh-machine tests (the VM: Windows 11 with Smart App Control, Windows 10), the 3-hour run, release v0.1. |

### Offcut fitting (7; now part of Offcut's "Link to Shorts" version, D-24)

Behind a new off-by-default flag. Listed here so the helper's contract serves them; their final wording belongs to that version's plan.

| Prompt | Content |
|---|---|
| F0 | The security header and its build check and tests (D-17); the privacy-policy paragraph. |
| F1 | Client: permission state, three ports at once, launch, poll, version check; `targetAddressSpace: "loopback"` on every call, one retry after the prompt, 60 s of polling (H1b). |
| F2 | Link box. Offcut's own checks (signed in, cloud available, room on the disk, the month's allowance) run **before** the download starts [A-4]. |
| F3 | The video kept in OPFS (D-18); supplied again by itself when Offcut asks for the file; the free-space sum from the helper's `free_bytes`; written in place from a worker, never through `createWritable` (H1b). |
| F4 | Cards: install with the three steps (keep the download, "More info", "Run anyway") per browser, allow access, blocked by Windows (D-19). |
| F5 | Part picker, for videos over 2.5 hours. |
| F6 | Error-code analytics; one browser test with the fake helper **under the production headers**. |

**Helper: 21 prompts to write.** Later: the Microsoft Store version (next after v0.1), a queue of links (D-34), Mac.

## 6. "Done" before fitting into Offcut

Each line is a measured check, on a new Windows user and then on the VM (Windows 11 and Windows 10), in Chrome and Edge:

1. Setup from R2 → Run anyway → installed with no admin prompt; the time from the click on the test page to a running helper is recorded.
2. Each trial video arrives as a `File` that Offcut's `route_probe` accepts, at 1080p and at 720p, with the original voice.
3. **Captions and stills are on the test page before the download ends**; the time from paste to captions is recorded; only one caption track was requested.
4. One 3-hour source end to end; the disk peak is at most 2.2 × the file.
5. A video over the limit works through a chosen part.
6. Every refusal case shows its contract message; a video without captions or stills still downloads.
7. Cancel works; a download resumes after sleep and after a network drop; the helper's copy is gone after `received`.
8. yt-dlp updates itself with its signature checked; the helper updates itself from a signed manifest; a withdrawn release is refused.
9. Uninstall while running leaves nothing behind.
10. A Windows user name with non-English letters works.
11. On a PC with Smart App Control on, the page shows the "blocked by Windows" card.
12. CI is green with no real YouTube calls; the contract is frozen.

## 7. Known limits of v1

- The browser warns on the download and SmartScreen warns once on install (three extra clicks; H1b); Chrome asks once for access to apps on this device.
- PCs with Smart App Control on can't use the link box until the Store version (D-19).
- Antivirus can stop yt-dlp on some PCs: the user sees `tool_blocked`'s message.
- A bot check from YouTube can't be solved by us; age-restricted and members-only videos stay refused.
- Another program on the same PC could take the helper's port and pose as it. A built-in key can't stop local malware; the helper promises protection from **other websites**, not from programs already on the PC [E-2].
- Part and range cuts land on a keyframe or fragment edge (a few seconds), never on an exact frame.
- A part of a video whose files have no index costs the whole download at 720p (D-7); none of the files checked in H1 lacked one.
- YouTube's automatic captions often have no punctuation (3 of 7 English tracks measured) and get some words wrong; the helper reports what it measures and corrects nothing.
- Stills are small (YouTube's storyboard size) and may be missing on some videos; a card then shows no picture.
- One video at a time (D-34).

## 8. Link to Shorts: the founder's decisions for Offcut's version

Not built in this project. Recorded here so that version's plan starts from them. Offcut's own limits and rules are checked again when that plan is written.

**What the user does**
1. Opens **Link to Shorts** and pastes a YouTube link (videos up to 2.5 hours; D-29, D-35).
2. Within about a minute sees **every moment found, up to 30, best first** (D-31), each as a card: a still frame, a title, the spoken lines, its length (D-26). The video downloads meanwhile, with a progress bar; the user should have something to do until the shorts are ready.
3. Ticks, unticks and renames; can type **"find a moment about …"** to add moments (D-32).
4. Gets the ticked moments as finished shorts, previews first, as on today's long page.

**Rules**
- **Transcript** (D-27): YouTube's captions are filtered; pass → no cloud transcription; fail → the list from YouTube's captions, the ticked moments transcribed by Offcut; none → transcribed after the download.
- **Languages** (D-30): English at launch; Hindi and Hinglish later, with Offcut's own transcription.
- **Dropped files** stay at 45 minutes for now (D-29).
- **Plans** (D-33): $15 = 50 hours a month, counted when the moment list is made, a link not counted twice in a month; Free = 1 video a month.
- **Speakers** (D-22): Offcut's framing as it is.
- **Later:** a queue of links (D-34); Hindi and Hinglish; dropped files up to 2.5 hours; the "find a moment" box folding into the chat editor.

**What that version has to build** (my estimate: about 35–48 prompts with the fitting; its own plan makes it exact)
- sources up to 2.5 hours: the source limit, the 400,000-samples-per-track cap [A-5], the AI plan over a long transcript in parts with a final ranking, up to 30 moments a source (10 today);
- to decide there: download the whole video, or only the ticked moments. H1 showed a range arrives in seconds (44 minutes in 36 s), so previews of ticked moments need not wait for the whole file;
- YouTube's captions as the transcript: the filter, the word list into Offcut's transcript type, punctuation and sentence handling for tracks without any;
- the page: cards with stills, tick and rename, the "find a moment" box, progress, resume after a reload;
- transcription of ticked moments only;
- the allowance counted in hours;
- the fitting F0–F6.

**Numbers still owed before that plan is written**
- YouTube's word mistakes against Offcut's own transcription on real episodes (sets the filter's pass mark; needs real transcription calls, so it is that version's experiment, not H1's).
- DeepSeek's current price per episode (the 3–6 cents is an estimate).
