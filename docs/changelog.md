# Offcut Helper — changelog

## Entry 1 — H0: plan, repo (2026-12-16)
- Founder's consultation of 2026-12-16 recorded as decisions D-1 to D-16 in `docs/plan.md`: zero fees; v1 an unsigned per-user setup exe (SmartScreen "Run anyway" once), Microsoft Store later; private code; runs only when needed; Origin/Host checks, no pairing; user picks 1080p or 720p; user picks a part over the source limit; captions and smart download in the contract; ~80 MB with Deno and an LGPL ffmpeg; YouTube links only; file deleted after handoff; error codes only; name "Offcut Helper"; VM test; trial videos picked by Claude.
- Facts behind them (checked 2026-12-16): Azure Artifact Signing closed to individuals in India; EV no longer skips SmartScreen; Store free for individuals since 2025-09; yt-dlp needs a JS runtime (Deno default); Chrome 142+/Edge 143+ ask once for loopback access.
- `CLAUDE.md` points to the plan; `.gitignore` keeps videos, builds and secrets out.
- Tests: none (docs only).

## Entry 2 — H0b: plan v2 from the audit (2026-12-16)
- An independent session audited plan v1; its report is `docs/audit-2026-12-16.md`. Its claims about Offcut's code were re-checked and hold (the security header names one host and a build check enforces it; a dropped file lives in memory only and is asked for again after a reload; Offcut's checks run after it has the file; 400,000 samples per track). Its web claims are to be measured by the trials.
- Founder's answers, recorded as D-17 to D-23: Offcut's header may allow the helper's three ports; the page keeps a link video in OPFS until the next video; with no fast part method, the whole video at 720p then cut; Smart App Control PCs are told to drop the file, the Store version is next after v0.1; yt-dlp updates automatically with its signature checked and a block list; Dodo is not asked; speakers and legal unchanged.
- Plan changes: the link is rebuilt from the video ID and never passed through; fixed yt-dlp flags; a codec filter that keeps the original voice, with a fallback order; progress over fetch, not EventSource; no special Chrome headers; Origin required on every call; hard caps; no faststart; outputs judged by Offcut's own route_probe; a signed update manifest; the install card's three cases; a measurable "done".
- Prompts: a second trial (H1b, Windows and browser) before the contract; the fake yt-dlp and CI move to H3; H7 and H9 split; the installer before the self-update; new H15 (logs, "Copy details"); fitting grows to F0–F6. About 28 prompts in all.
- `.gitignore` also keeps out captions, logs, programs, archives and keys.
- Tests: none (docs only).

## Entry 3 — H0c: plan v3 from the brainstorm; the captions check (2026-12-16)
- **Brainstorm with the founder (evening).** Recorded as D-24 to D-35 in `docs/plan.md`, and as a brief for Offcut's version in its new §8:
  - a new Offcut page, "Link to Shorts", as Offcut's next version after V6.7, before layers; the fitting F0–F6 moves into that version's plan;
  - picks first: the moment list (all found, up to 30, best first, cards with a still frame) appears within about a minute while the video downloads;
  - YouTube's captions are filtered: pass → no cloud transcription; fail → the list from YouTube's captions and only the ticked moments transcribed by Offcut;
  - videos up to 2.5 hours on the page; dropped files stay at 45 minutes for now;
  - English at launch, Hindi and Hinglish later with Offcut's own transcription;
  - a "find a moment about …" box in the page's first version;
  - $15 = 50 hours a month, counted when the list is made; Free = 1 video a month;
  - later list: several links in a queue.
- **Plan changes for the helper:** captions and stills come from the probe, before and beside the download job (D-8 revised, new D-25, D-26, D-28); one caption track per video; the helper measures the track and Offcut judges it; cleaning rules for tags, speaker marks and times; new calls `GET /v1/probes/{id}/captions` and `…/stills`; new code `stills_unavailable`; H10 becomes H6b and moves before the job, new H6c (stills); H1 also measures the storyboard images, the time to captions, and automatic words against creator captions; "done" gains a line. Helper: 21 prompts to write.
- **Captions check** (captions only, no video; yt-dlp 2026.12.12 as a separate copy in the kit, checksum matched; 8 English and 3 Hindi or Hinglish episodes of 64 to 165 minutes, picked from a search):
  - a caption track: 11 of 11; fetched in 12 to 19 s each (two tracks asked, 2 s pause);
  - each word with its own start time: 10 of 11 (every automatic track); the eleventh has only creator captions, timed by line, 7 words a line;
  - punctuation on the English automatic tracks: 4 of 7 fully punctuated (5.9 to 7.8 sentence ends per 100 words), 3 of 7 none at all;
  - speaker-change marks (`>>`): 3 of 7 English automatic tracks (136 to 912 marks);
  - the whole episode covered: 11 of 11; longest gap 4 to 10 s on English, up to 28 s on Hindi;
  - time going back: 7 cases, on one episode;
  - bracket tags (`[music]` and the like): 0 to 85 per episode;
  - Hindi and Hinglish: 98 to 100% Devanagari, English words included;
  - asking for `en` as well as `en-orig` (or `hi` with `hi-orig`): "HTTP Error 429: Too Many Requests" on the second track in 5 of 11 runs; where both arrived they were the same words.
  - Not measured: how many words YouTube gets wrong (needs a reference transcript; H1 and Offcut's version).
  - Scripts, lists and results are in the kit (`captions-check/`), outside the repo.
- `CLAUDE.md` points to plan v3.
- Tests: none (docs only).

## Entry 4 — H1: Trial A, yt-dlp on this PC (2026-12-16)
- Report: `docs/trials/h1-ytdlp.md`. Run on the founder's PC and home line with yt-dlp 2026.12.12 (a separate copy in the kit), Deno 2.9.8 and ffmpeg 9.0.2 already on the PC, and a kit tool that judges files with Offcut's own `route_probe` (Offcut read in place, unchanged). No video was kept.
- **Measured:**
  - 4 of 4 real downloads are files Offcut accepts (37 min 1080p; 3 h 19 min 720p, by a part; 30 min 1080p 60 fps; 100 min 720p with 13 dubs, original voice kept);
  - speed 4.3 to 5.0 MB/s on a 4.7 MB/s line: YouTube did not slow the downloads; a 3 h 19 min episode at 720p took 117 s;
  - disk peak 1.8 to 2.0 × the file;
  - the format string chose H.264 + AAC with the original voice on 10 of 10 videos (6 of 6 dubbed);
  - a part of a long video: the helper's own range fetch (the files' `sidx` index, byte ranges of at most 10 MB) fetched 44 minutes out of 3 h 19 min in 33.5 s and joined it in 1.9 s; accepted by Offcut. yt-dlp's built-in sections took 83 s for 2 minutes on the normal formats;
  - details in 6 to 10 s (yt-dlp's start alone 3.5 to 4.1 s); the caption file directly from the details' link in 3.8 s;
  - stills: 10 of 10 videos, WebP sheets of nine 320×180 frames, one frame per 10 s (160×90 on one older video);
  - YouTube's automatic words against a creator's own captions, one 165-minute episode: 7.3% of words differ (fillers included);
  - refusal signals for private, age-restricted (two forms), removed, unavailable, live now, a live stream without a recording;
  - no bot check and no warning in about 50 calls.
- **Not captured:** members-only, upcoming, blocked by country, DRM, the bot check's text (no example without signing in; H6 maps yt-dlp's fields and treats unknown texts as `unavailable`).
- **Plan changes** (`docs/plan.md`): D-7 and D-9 now rest on the proven range fetch (the 720p whole-video fallback only for a file without an index); H9a and H9b reworded, H9b is built; one yt-dlp call per video, the helper fetches captions, stills and ranges itself; the helper joins the streams itself (yt-dlp's own merge adds `faststart`); the format string is fixed; age-restricted and live are refused from the details' fields; §8 gains the option of fetching only the ticked moments.
- Left for H2: whether whole videos are fetched by the helper itself or by yt-dlp's downloader. Left for H14: the OpenPGP check of yt-dlp's signature (RSA, SHA-512).
- Tests: none (a trial; no product code yet).

## Entry 5 — H1b: Trial B, Windows and the browser (2026-12-17)
- Report: `docs/trials/h1b-windows-browser.md`. Sources of the trial: `trials/h1b/stub/` (a bare unsigned test program, standard library only) and `trials/h1b/page/` (the test page and its worker). The page was hosted for the trial on GitHub Pages in a small public repository the founder approved; the repository is private again and the page offline. The trial's link registration and log folder were removed from the PC.
- **Founder's decisions for this trial:** hosted on GitHub Pages; run in the founder's own Windows account (the new-user test with a non-English name moves to H13); run at once, the founder clicking and reporting what Windows and the browsers showed.
- **Measured (the founder's PC, Chrome 159 and Edge 159):**
  - the unsigned program: both browsers warned on the download and let it be kept; SmartScreen's blue box, "More info → Run anyway" worked; Defender did nothing;
  - the page reaching `127.0.0.1`: one browser prompt in each; only ordinary CORS preflights were sent; in Chrome the first plain call failed after "Allow" (13.6 s, nothing reached the program) and the call with `targetAddressSpace: "loopback"` answered in 26 ms; in Edge the plain call worked;
  - the link start: the browser's "Open Helper Trial?" box in both; 12.1 s (Chrome) and 4.6 s (Edge) from the page's click to the first answer, the person's click included; the program was ready 1.0 s after its start, nearly all of it the link's registry writes;
  - 4.4 GB from the program into OPFS, written in place from a worker: 25.2 s and 13.4 s, a byte checked in every chunk, and 16 bytes read back at position 4,399,999,000 all right; 1 GB through `createWritable`: 8.8 s;
  - disk: 6.35 GB used at the lowest point for 5.4 GB stored (the stream method's working copy); all returned after delete;
  - `navigator.storage.estimate()` reports the quota as "used + 10 GiB": no use for a free-space check;
  - the program's own checks: wrong origin, no origin, wrong `Host`, `localhost` as host, missing header all 403; a second start ends by itself; a range past 4 GB is served right.
- **Plan changes** (`docs/plan.md`): `targetAddressSpace: "loopback"` on every call and one retry after the prompt (the audit's "not needed" is replaced); polling after the link for at least 60 s; the link registered by the installer only; `hello` gains `free_bytes`; the install card has three steps per browser (D-2's wording); the page stores the video in place from a worker; the new-user test moves to H13.
- **Not tested:** Windows 10, Smart App Control, another antivirus, Brave (H17's VM covers the first two); more than 5.4 GB stored at once.
- Tests: the program's checks above, run by hand (a trial; no product code yet).

## Entry 6 — H2: contract v1 frozen (2026-12-17)
- **`docs/contract-v1.md`** is the contract between an Offcut page and the helper: where the helper listens (127.0.0.1; ports 38917, 41873, 46391), the checks on every call (`Host`, `Origin`, the header `X-Offcut-Helper: 1`, sizes), 30 error codes each with a status and an action, and the calls: `hello`, `update`, `probe`, thumbnail, captions and stills from the probe, jobs (whole video, one part, or up to 40 ranges), the progress stream, numbered files with byte ranges, `received`, cancel, and the reserved `release`.
- It writes down what the trials proved: `targetAddressSpace: "loopback"` and one retry on the page's side; `free_bytes` in `hello`; captions with their measurements and cleaning rules; stills as sheets with a grid; ranges cut on fragment edges with their real times reported; the file's exact form, judged by Offcut's own `route_probe`.
- **Tests without YouTube:** the fake yt-dlp and a fake YouTube, with 22 scripted video IDs covering every outcome a video can cause; the fake helper is the real helper started with `--fake`.
- **Change rule:** v1 only grows (new fields, calls, feature names); anything else is `/v2`.
- **`contract/v1/schema.json`** (JSON Schema), **18 example payloads** (15 that must pass, 3 that must be refused) and **`contract/v1/check.py`**, a checker that needs only Python's standard library and stops on any schema keyword it does not know.
- Decided here (technical, inside the plan): the three ports; the header's name; v0.1's allowed origin `https://offcut-one.vercel.app` (read from Offcut's own host check); files numbered because ranges give several; progress as full state lines; three codes added to the plan's list (`bad_request`, `not_found`, `probe_expired`); 5 resume tries; uncollected files deleted after 30 minutes.
- Left open for H7a, as a choice the contract does not see: whether whole videos are fetched by yt-dlp's downloader or by the helper's own fetcher.
- `docs/plan.md` §4 now points to the contract and lists what it fixed beyond the old outline. `CLAUDE.md` names the contract.
- Tests: `python contract/v1/check.py` → 18 of 18 examples behave as the contract says.

## Entry 7 — H3: workspace, hello, the checks, the fake yt-dlp, CI (2026-12-17)
- **Founder's decisions (2026-12-17):** the code lives in a private GitHub repository `offcut-helper` (created; branch `build-v0.1` pushed with H0–H2), pushed after each batch; the CI workflow runs only when someone presses "Run" (no paid minutes otherwise); the tray and installer use Offcut's existing logo (H5, H13); Phase 1 (H3–H5) runs through, with one report at its end.
- **Workspace** (Rust 1.99, pinned in `rust-toolchain.toml`; C runtime linked in): `helper-core` (contract constants, the 30 error codes with status, action and message, `hello`, random IDs and free disk space through two Windows calls, the only `unsafe` code), `helper-server` (a strict HTTP/1.1 reader and writer, the §2 checks, the routes), `helper-app` (the program, `offcut-helper.exe`), `fake-ytdlp`.
- **Libraries:** `serde`, `serde_json`, `windows-sys` (Microsoft's own bindings), taken from this PC's cache (built offline; nothing downloaded or installed).
- **Server:** listens on 127.0.0.1 only, the first free port of 38917, 41873, 46391; checks `Host`, then `Origin`, then `X-Offcut-Helper: 1`, refusing with a bare `403` (CORS only when the origin is allowed, so the page can read it); a repeated `Host`, `Origin` or header is refused; request head and body at most 16 KB, a too-large body still passes the checks before its `400 bad_request`; chunked bodies, a second request on one connection and anything malformed get a bare `400`; at most 32 connections at once. `GET /v1/hello` is served (real free disk space, `features` empty); the other contract calls answer `501 not_supported` until their prompts, any other path `404 not_found`.
- **`--fake`** is accepted in a debug build or with the `fake` build feature only; `--origin` and `--free-bytes` work in that mode only. The localhost origins are allowed in debug builds only.
- **fake-ytdlp:** `--version` and the details mode (`-J`) for all 22 scripted IDs of contract §10 (details in yt-dlp's own shape with every link pointing at the fake YouTube; refusals by field and by yt-dlp's own error texts; `FAKEbot0002` fails once, then succeeds). Its download modes come with the job (H7a), when the fake YouTube serves media.
- **CI:** `.github/workflows/ci.yml`, by hand only: format, clippy with warnings as errors, the tests, the contract checker. Not run on GitHub yet.
- **Tests:** 40 pass, 0 fail (`cargo test --workspace`): core 11 (origins, the codes and actions equal the schema's, error bodies, IDs, free space), server 8 unit + 11 over a real socket (hello's fields equal the contract example's at every level, every refusal, preflight, errors, oversized and malformed requests, dev origins, port fallback, 20 callers at once), fake 8 (its IDs equal the contract's table, details, refusals, the one-time bot check). `cargo clippy -D warnings` clean; `cargo fmt` clean.
- **Release smoke run:** `offcut-helper.exe` 283 KB; `hello` answered with 12.4 GB free; a localhost origin and `--fake` refused; with 38917 held by another program (the H1b trial program, still open) the helper took 41873, a second copy took 46391, a third exited with "none of its ports is free". Detecting a running copy instead of taking the next port is H5's single-instance rule.

## Entry 8 — H4: the test page (2026-12-17)
- **`testpage/`** stands where Offcut's "Link to Shorts" page will, in the order of D-25: find the helper → paste a link → the video's details and thumbnail → YouTube's captions with their measurements, and six still frames cut from the stills sheets (as moment cards will) → the download's progress from the event stream, with Cancel → the file copied into the browser's private storage in place from a worker, resuming by byte range → `received` → `onFile(file)`, the stand-in for Offcut's `DropZone`, which plays the video. A reload during a download picks the job up again from `GET /v1/jobs`. Errors show the contract's code and action; with no helper, the page shows one of three cards (allow access, install, blocked by Windows).
- **`testpage/client.js`** is the page's side of the contract, kept free of UI so Offcut's fitting (F1) can take it over: the three ports at once, `targetAddressSpace: "loopback"` and one retry (H1b), the start by link with 60 s of polling, every call, the progress stream (a broken stream is opened again).
- **`tools/mock-helper.py`** speaks the contract with a 20-second generated video, for the page only, until H6 to H8 build the real calls (Python standard library; ffmpeg makes the samples; it never shares a port another program holds).
- **`tools/testpage-e2e.mjs`** drives the page in the installed Chrome (headless, a throwaway profile) through `playwright-core` borrowed from Offcut's installation (nothing installed); `REAL_HELPER=<exe>` runs it against the real helper instead.
- **Tests:** against the mock, 10 of 10: found on its port; a link through details, captions, six stills, the download, storage, `received` and `onFile`, the 20-second video playing; `private`, `link_not_supported` and `too_long_pick_part` shown by code; a chosen part; a video without captions or stills still arriving; cancel; a reload mid-download picked up again; the install card with no helper. Against the real debug helper, 3 of 3: found; a link answered `not_supported` (until H6); the install card.
- **Not checked:** the page's SHA-256 check of the stored file (the browser has no streaming hash; the size is checked); the permission card in a real browser prompt (checked by hand in H1b).
- **For H11 (noted here):** on Windows another program can bind the same port with `SO_REUSEADDR`; the helper should set `SO_EXCLUSIVEADDRUSE` on its socket.

## Entry 9 — H5: tray, one copy, the start link, the idle quit (2026-12-17)
- **The start link:** the helper starts with nothing, or with exactly `offcut-helper://start` (a trailing `/` allowed, the scheme in any case, as browsers may change it). Any other `offcut-helper:` link (another path, a query, a fragment, the link twice) exits with code 2 before anything starts, and the message never repeats the link (D-13).
- **One copy per Windows session:** a named lock (`Local\OffcutHelper-v1`). A second copy, started by the link while the first runs, waits up to 2 s (in case the first is just quitting), then exits 0 without serving: the page finds the first on its port. This replaces H3's behaviour of a second copy taking the next port.
- **Idle quit (contract §7, D-4):** `helper-core`'s idle clock counts jobs, open event streams and waiting files (each holds a guard from H7a on); 10 minutes after the last of them, or after the start, the helper quits. A `hello` alone does not keep it running.
- **Tray:** Offcut's logo (a white O on violet, drawn by `tools/make-icon.py` into `crates/helper-app/assets/`: 16 and 32 px PNGs and a 16–256 px `.ico` for the installer), tooltip "Offcut Helper". Its plain-text menu opens by right click, left click or the keyboard: a greyed line with the version and port, then "Quit Offcut Helper". The icon comes back if Explorer restarts. If Windows offers no tray, the helper runs without one. "Copy details" joins the menu in H15.
- **Developer switches** (a debug build or the `fake` feature; the installer's build refuses each with code 2): `--register-link` / `--unregister-link` write or remove the link under `HKEY_CURRENT_USER\Software\Classes` (the installer does this from H13; the helper never registers at start), `--link-key`, `--port` (one port, 0 = any), `--instance` (the lock's name), `--no-tray`, `--idle-seconds`; `--origin` and `--free-bytes` now need `--fake` and are refused without it.
- **Release build:** no console window (Windows' GUI subsystem); 292 KB.
- **Libraries:** none new; more of `windows-sys`'s modules (tray, windows, registry, lock), from the cache.
- **Tests:** 58 pass, 0 fail (`cargo test --workspace`; 18 new): idle clock 5 (the limit from start and from the last end, never while busy, the guard), arguments 6 (the start link's accepted forms, 10 refused links, the error hides the link, developer switches refused in the installer's build and read in a debug build, incomplete arguments), the program 7 (refused links exit 2, started by the link it serves `hello`, a second copy gives way and the first still serves, idle quit with and without the tray, the lock freed after a quit, the link switch writes `"…offcut-helper.exe" "%1"` and removes it). Clippy with warnings as errors clean; format clean.
- **Checked by hand:** with the tray, the icon was shown and the helper quit itself after 3 idle seconds (exit 0); the release build refused `--port`, `--fake` and a wrong link with code 2.
- **Not yet:** the `.exe` file's own icon in Explorer (needs a resource step, with the installer in H13); the icon at high display scaling may be the 16 px one enlarged until the program declares its DPI awareness (H13's manifest).
