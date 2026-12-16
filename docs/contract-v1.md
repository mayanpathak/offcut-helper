# Offcut Helper — contract v1 (frozen 2026-12-17)

The calls between an Offcut page and the helper on the same computer. **Frozen:** from here on v1 changes only by adding (§12). The machine-readable form is `contract/v1/schema.json`, with example payloads in `contract/v1/examples/` and a checker (`python contract/v1/check.py`, standard library only); where the schema and this text disagree, this text is right and the schema is corrected.

It rests on the plan (`docs/plan.md`, D-1 to D-35) and the two trials (`docs/trials/`). "Page" means Offcut's web page; "helper" means the program.

## 1. Where the helper listens

- Address: `http://127.0.0.1:<port>` only. Never `localhost`, never another interface.
- Ports, tried in this order: **38917, 41873, 46391**. The helper takes the first one free. The page asks all three at once and uses the one that answers `hello` correctly.
- All paths begin with `/v1`.
- One helper per Windows user. A second start finds the first and ends.

## 2. Rules for every call

**The helper checks, in this order, before anything else:**

| Check | Rule | If it fails |
|---|---|---|
| `Host` | exactly `127.0.0.1:<its port>` | `403`, empty body, no CORS headers |
| `Origin` | present, and exactly one of the allowed origins | `403`, empty body, no CORS headers |
| The custom header (not on `OPTIONS`) | `X-Offcut-Helper: 1` | `403`, empty body |
| Sizes | request head ≤ 16 KB; body ≤ 16 KB | `400 bad_request` |

- **Allowed origins** are compiled into the helper. v0.1: `https://offcut-one.vercel.app`. A debug build also allows `http://localhost:<any port>` and `http://127.0.0.1:<any port>`. A new Offcut address needs a helper release that names it.
- **CORS:** `Access-Control-Allow-Origin: <the caller's origin>` (never `*`), `Vary: Origin`, `Access-Control-Expose-Headers: Content-Length, Content-Range, Content-Type`. Every response also carries `Cross-Origin-Resource-Policy: cross-origin` and `Cache-Control: no-store`.
- **Preflight** (`OPTIONS`): `204` with `Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS`, `Access-Control-Allow-Headers: x-offcut-helper, content-type`, `Access-Control-Max-Age: 600`.
- **The page's side:** every `fetch` sets the custom header, `cache: "no-store"` and `targetAddressSpace: "loopback"`; after the browser's permission prompt it tries once more (H1b).
- **Bodies** are JSON in UTF-8 (`Content-Type: application/json`), except files and images. Times are whole milliseconds. Sizes are bytes. Unknown fields in a request are ignored; the page ignores unknown fields in an answer.
- **IDs** (`probe_id`, `job_id`) are 32 lowercase hex characters (128 random bits). An unknown or expired one answers `404 not_found`.

## 3. Errors

Every failure after §2's checks answers with a status and this body:

```json
{ "error": { "code": "age_restricted", "message": "This video is age-restricted, so it can't be fetched.", "action": "pick_another", "detail": {} } }
```

- `code`: one of the list below. The page decides by the code alone.
- `message`: plain English for the user. It never contains the link, the video's ID or its title.
- `action`: what the page should offer: `pick_another` (another link), `retry` (the same call again later), `update_helper`, `free_disk`, `pick_part`, `drop_file` (give the video file instead), `none`.
- `detail`: optional numbers the page may show (for example `needed_bytes`, `free_bytes`, `limit_ms`).

| Code | Status | Action | When |
|---|---|---|---|
| `bad_request` | 400 | `none` | malformed JSON, a missing field, a value out of range |
| `link_not_supported` | 400 | `pick_another` | not a YouTube video link (§5) |
| `playlist` | 400 | `pick_another` | a playlist link with no video in it |
| `not_found` | 404 | `none` | an unknown path, probe or job |
| `probe_expired` | 410 | `retry` | the probe is older than its `expires_at_ms`; probe again |
| `private` | 422 | `pick_another` | a private video |
| `age_restricted` | 422 | `pick_another` | age-restricted (an error from YouTube, or `age_limit` ≥ 18 in the details) |
| `members_only` | 422 | `pick_another` | for channel members or paid subscribers only |
| `unavailable` | 422 | `pick_another` | deleted, removed, never existed, or a refusal the helper does not know |
| `geo_blocked` | 422 | `pick_another` | not available in the user's country |
| `drm` | 422 | `pick_another` | protected content |
| `live` | 422 | `pick_another` | live now, or a live stream with no recording yet |
| `upcoming` | 422 | `pick_another` | not started yet |
| `too_long_pick_part` | 422 | `pick_part` | longer than the job's `max_duration_ms`, or than the helper's own cap, with no part chosen |
| `no_supported_format` | 422 | `pick_another` | no video and sound in a codec the job accepts |
| `captions_unavailable` | 404 | `none` | the video has no caption track in that language |
| `stills_unavailable` | 404 | `none` | the video has no still frames |
| `not_supported` | 501 | `none` | a feature this helper lacks (see `features`), `release`, or ranges on a video without an index |
| `helper_busy` | 409 | `retry` | a job is already running |
| `no_network` | 503 | `retry` | the computer is offline or YouTube can't be reached |
| `bot_check` | 503 | `retry` | YouTube asked to confirm the user is not a robot (after the helper's one retry) |
| `rate_limited` | 503 | `retry` | YouTube answered "too many requests" (after the helper's one retry) |
| `extract_failed` | 502 | `update_helper` | YouTube's page could not be read; usually cured by a newer yt-dlp |
| `needs_update` | 503 | `update_helper` | a tool is missing or too old, and an update is under way or needed |
| `helper_outdated` | 426 | `update_helper` | the helper is on its block list or below the lowest allowed version |
| `tool_blocked` | 500 | `drop_file` | antivirus or Windows stopped yt-dlp, Deno or ffmpeg |
| `merge_failed` | 500 | `retry` | joining video and sound failed |
| `disk_full` | 507 | `free_disk` | less free space than the job needs (`detail.needed_bytes`, `detail.free_bytes`) |
| `cancelled` | 409 | `none` | the job was cancelled |
| `internal` | 500 | `retry` | anything else |

Page-only states, never sent by the helper: permission denied, not installed, blocked by Windows.

A failed job carries the same `error` object in its state (§7).

## 4. Discovery

### `GET /v1/hello`

```json
{
  "app": "offcut-helper",
  "version": "0.1.0",
  "api": 1,
  "api_minor": 0,
  "features": ["captions", "stills", "part", "ranges"],
  "caps": { "max_duration_ms": 14400000, "max_bytes": 17179869184 },
  "free_bytes": 15032385536,
  "tools": { "ytdlp": "2026.12.12", "deno": "2.9.8", "ffmpeg": "8.0" },
  "busy": false,
  "update": { "state": "none" }
}
```

- `app` is always `offcut-helper`: the page uses a port only if this is right.
- `features` names what this helper can do. The page checks a name before using the call behind it: `captions` (§6), `stills` (§6), `part` and `ranges` (§7). Later features get new names.
- `caps`: the helper's own limits, whatever a job asks (4 hours; 16 GiB a file).
- `free_bytes`: the real free space of the disk that holds the user's profile. The browser's own figure is made up (H1b), so the page's room check uses this one.
- `busy`: a job is running.
- `update.state`: `none`, `available`, `downloading`, `ready` (applied at the next idle moment), or `failed`. `update.version` names the version when there is one.

### `POST /v1/update`
Asks the helper to check for and apply updates now (itself and its tools). Answers `202` with the `update` object. While a job runs, the update waits. A Store build answers `501 not_supported`.

## 5. Probe

### `POST /v1/probe`

Request: `{ "url": "<what the user pasted>" }` (at most 2,000 characters).

**The link rule.** The helper never passes this text on. It accepts only:
- hosts `youtube.com`, `www.youtube.com`, `m.youtube.com`, `youtu.be`, with `https://`, `http://` or no scheme;
- shapes `/watch?v=<ID>`, `/shorts/<ID>`, `/live/<ID>`, `/embed/<ID>`, and `youtu.be/<ID>`;
- an `<ID>` of exactly 11 characters from `A–Z a–z 0–9 _ -`.

It then builds `https://www.youtube.com/watch?v=<ID>` itself. Other parameters (a playlist, a start time) are dropped. A playlist link with no video ID answers `playlist`; anything else `link_not_supported`.

Answer `200`:

```json
{
  "probe_id": "5f0c…",
  "video_id": "abcdefghijk",
  "title": "…",
  "channel": "…",
  "duration_ms": 6028000,
  "chapters": [ { "title": "…", "start_ms": 0, "end_ms": 421000 } ],
  "heights": [
    { "height": 1080, "fps": 30, "codec": "avc1", "bytes": 1183500286 },
    { "height": 720, "fps": 30, "codec": "avc1", "bytes": 341924547 }
  ],
  "audio": { "language": "en", "is_original": true, "dubbed_languages": 13 },
  "captions": [ { "language": "en", "kind": "auto" } ],
  "stills": true,
  "ranges": true,
  "thumbnail": "/v1/probes/5f0c…/thumbnail",
  "expires_at_ms": 1797460000000
}
```

- `title` and `channel` are for the page to show. The helper keeps them in memory only and never writes them to disk or to a log.
- `heights`: what a job can ask for, highest first, one entry per height the page may choose (1080 and 720 when they exist), each already matched with the original-language sound. `bytes` is the expected file size (video + sound); it may be off by a few per cent. `codec` is `avc1` in v0.1.
- `audio`: the sound track every job will carry: the original language. `dubbed_languages` counts the dubs that were passed over.
- `captions`: at most one entry per language, already chosen by the rule of §6. Empty when there are none.
- `stills`, `ranges`: whether the §6 stills and the §7 ranges will work for this video.
- **The page decides whether the video fits its own limit**; the helper refuses only what breaks its own caps.
- A probe lives until `expires_at_ms` (some hours; the links inside expire) or until the helper quits. After that: `probe_expired`.
- A refused video answers with its §3 code; no probe is made.
- Typical time: 6 to 10 seconds (H1).

### `GET /v1/probes/{probe_id}/thumbnail`
The video's thumbnail as an image (`image/jpeg` or `image/webp`). The page shows it through a `blob:` address.

## 6. Captions and stills (from the probe; no job needed)

### `GET /v1/probes/{probe_id}/captions?language=en`

`language` defaults to the video's own language. v0.1 serves the original-language track only: the automatic track of the spoken language (YouTube's `<lang>-orig`); if there is none, the creator's own track in that language. One track is fetched per call, never two (D-28).

Answer `200`:

```json
{
  "language": "en",
  "kind": "auto",
  "word_timed": true,
  "words_count": 21019,
  "sentence_ends_per_100_words": 7.8,
  "speaker_marks": 0,
  "tags_dropped": 85,
  "covers_ms": [1200, 6026400],
  "longest_gap_ms": 10400,
  "words": [ { "text": "So,", "start_ms": 1200, "end_ms": 1480 }, { "text": "I", "start_ms": 1480, "end_ms": 1600, "speaker_change": true } ],
  "lines": []
}
```

- `kind`: `auto` (YouTube's speech recognition) or `creator` (uploaded by the channel).
- `word_timed`: `true` when every word has its own time. Then `words` is filled and `lines` is empty. A creator track is timed by line: `word_timed` is `false`, `lines` is filled (`{ text, start_ms, end_ms }`) and `words` is empty.
- **The measurements** (for Offcut's filter, D-27): `words_count`; `sentence_ends_per_100_words` (words ending in `.`, `?` or `!`, per 100 words, one decimal); `speaker_marks`; `tags_dropped`; `covers_ms` (first word's start, last word's end); `longest_gap_ms` (the longest stretch with no word starting).
- **Cleaning, always applied:**
  - a bracket tag such as `[music]` or `[applause]` is dropped and counted in `tags_dropped`;
  - YouTube's `>>` is dropped, counted in `speaker_marks`, and sets `speaker_change: true` on the next word;
  - text is otherwise passed on as YouTube wrote it: its spelling, capitals and punctuation are not corrected;
  - a word's `start_ms` is never lower than the word before it (it is raised to that word's start);
  - for an automatic track, a word's `end_ms` is the next word's `start_ms`; the last word of a caption line ends when that line ends.
- No track: `404 captions_unavailable`. YouTube answering "too many requests" after one retry: `503 rate_limited`.
- Typical time: about 4 seconds for a 3-hour episode (H1).

### `GET /v1/probes/{probe_id}/stills`

Answer `200`:

```json
{ "tile_width": 320, "tile_height": 180, "columns": 3, "rows": 3, "interval_ms": 10000, "frames": 1195, "sheets": 133, "format": "image/webp" }
```

- Frame `k` (from 0) shows the video at about `k × interval_ms`. It is on sheet `floor(k / (columns × rows))`, at position `k mod (columns × rows)`, counted left to right, then top to bottom.
- The helper offers the largest size the video has (320×180 on most; 160×90 on some older ones). The last sheet may be partly empty.
- No stills: `404 stills_unavailable`.

### `GET /v1/probes/{probe_id}/stills/{n}`
Sheet `n` (from 0) as an image of the stated `format`. The page cuts the tile it needs.

## 7. Jobs

**One job at a time.** A second `POST /v1/jobs` while one is queued, running or waiting to be collected answers `409 helper_busy` (D-34).

### `POST /v1/jobs`

```json
{
  "probe_id": "5f0c…",
  "height": 1080,
  "accept": ["avc1"],
  "max_duration_ms": 9000000,
  "part": { "start_ms": 5400000, "end_ms": 8040000 }
}
```

| Field | Rule |
|---|---|
| `probe_id` | a live probe |
| `height` | `1080` or `720`. The helper delivers the highest H.264 stream not above it |
| `accept` | the video codecs the page takes. v0.1 knows `avc1`; without it: `no_supported_format` |
| `max_duration_ms` | the page's own limit for one file. A whole video longer than this, or than the helper's cap: `too_long_pick_part` |
| `part` | optional: one time range; the job delivers one file holding it |
| `ranges` | optional: 1 to 40 time ranges, in order, not overlapping; the job delivers one file per range |
| `audio_language` | reserved; v0.1 always delivers the original language and ignores it |

- `part` and `ranges` cannot both be given. Neither: the whole video.
- Each range needs `0 ≤ start_ms < end_ms ≤ duration_ms`, and a length of at most `max_duration_ms`.
- **A range is cut on fragment edges**, never re-encoded: the file starts up to about 6 seconds before `start_ms` and ends up to about 6 seconds after `end_ms`. Each file's real times are reported (below).
- Before starting, the helper needs free disk of 2.2 × the expected size: else `507 disk_full`.

Answer `201`: the job's state.

### The job's state: `GET /v1/jobs/{job_id}`

```json
{
  "job_id": "9a1e…",
  "probe_id": "5f0c…",
  "state": "downloading",
  "phase": "video",
  "bytes_done": 104857600,
  "bytes_total": 1183500286,
  "speed_bps": 4700000,
  "eta_ms": 229000,
  "height": 1080,
  "fps": 30,
  "codec": "avc1",
  "audio_language": "en",
  "files": [],
  "error": null
}
```

- `state`: `queued` → `downloading` → `joining` → `ready`; or `failed`; or `cancelled`.
- `phase`: `video`, `audio` or `ranges` while downloading; `null` in every other state.
- `bytes_done`, `bytes_total`, `speed_bps` (bytes a second), `eta_ms`: for the progress bar. `eta_ms` is `null` when unknown.
- `height`, `fps`, `codec`, `audio_language`: what is really being delivered (known from the probe, so set from the first state on).
- `files`, filled when `ready`, one per range (one in all for a whole video or a part):

```json
{ "index": 0, "path": "/v1/jobs/9a1e…/files/0", "bytes": 125829189, "duration_ms": 2640037, "start_ms": 5398393, "end_ms": 8038430, "sha256": "…" }
```

  `start_ms` and `end_ms` are the file's real place in the video (for a whole video: `0` and the duration).
- `error`: the §3 object when `failed`; else `null`.

### `GET /v1/jobs`
`{ "jobs": [ <state>, … ] }`: every job the helper still holds (running, or waiting to be collected). After a reload the page finds its job here.

### `GET /v1/jobs/{job_id}/events`
A stream the page reads with `fetch` and a reader: `Content-Type: application/x-ndjson`, one JSON object per line.

- The first line is the job's full state. Then a full state line at each change of `state` or `phase`, and at most twice a second while bytes move.
- A line `{"keepalive":true}` at least every 15 seconds when nothing changes.
- The stream ends after the line whose `state` is `ready`, `failed` or `cancelled`.
- If the stream breaks, the page opens it again; nothing is lost, since each line is a full state.

### `GET /v1/jobs/{job_id}/files/{index}`
The file: `Content-Type: video/mp4`, `Content-Length`, `Accept-Ranges: bytes`. A single `Range: bytes=a-b` (or `a-`) is honoured with `206` and `Content-Range`; several ranges in one header answer `416`. Before `ready`: `409` with code `helper_busy`.

### `POST /v1/jobs/{job_id}/received`
The page has stored every file. The helper deletes its copies and forgets the job. `204`.

### `DELETE /v1/jobs/{job_id}`
Cancels a running job, or drops a finished one. The helper stops its tools, deletes the job's folder and forgets the job. `204`. Open event streams end with a `cancelled` line.

### `POST /v1/jobs/{job_id}/release`
Reserved for a later design in which Offcut reads straight from the helper. `501 not_supported`.

### What the helper does by itself
- **Resume:** after sleep, a lost network or a crashed tool, the helper tries again in the same job folder (up to 5 times, then `failed`); the bytes already fetched are kept. The page sees `downloading` throughout.
- **Leftovers:** a job nobody collects is deleted 30 minutes after it became `ready`, and every job folder is deleted at the helper's start.
- **Idle:** the helper quits 10 minutes after the last moment with a job, an open event stream or a file waiting.

## 8. The file

- A normal MP4 (not fragmented), `moov` after the data, no `faststart`.
- One video track: H.264 (`avc1`), at the delivered height, at the source's frame rate (up to 60), never re-encoded.
- One sound track: AAC-LC, the original language, never re-encoded.
- Starts at time 0 on a keyframe; the sound starts within one sound frame (about 23 ms) of the picture.
- No title, no description, no link and no video ID in the file's metadata.
- **The test of "right":** Offcut's own `route_probe` accepts it on the long page (for a file within Offcut's length limit), as in H1.

## 9. What the helper never does

- It never sends the link, the video's ID, the title or the channel anywhere but back to the page, and never writes them to disk or a log (D-13).
- It never fetches anything but YouTube's own hosts and the helper's update files.
- It never keeps a video after `received`, a cancel, or the 30-minute rule.
- It never reads the browser's cookies and never signs in to anything.

## 10. The fake YouTube and the fake yt-dlp (for tests; no real call in CI)

- **The fake yt-dlp** is a small program built with the helper's tests. It takes the place of `yt-dlp.exe`, understands only the arguments the helper uses, and answers from stored samples in `tests/samples/` (details saved from real videos in H1, with links pointed at the fake YouTube).
- **The fake YouTube** is a local server started by the tests. It serves small generated media in YouTube's own layout (an index at the start, fragments after it), caption files and still sheets.
- **Scripted videos**, by ID. Each makes the helper give the stated outcome, so every code of §3 that comes from a video can be tested:

| Video ID | Outcome |
|---|---|
| `FAKEok00001` | a 60-second video: 1080p and 720p, automatic captions with word times and punctuation, stills |
| `FAKEok00002` | a 20-minute video (generated, tiny bitrate): chapters, automatic captions without punctuation, speaker marks and tags |
| `FAKEok00003` | creator captions only (line-timed); 13 dubbed sound tracks; 60 fps |
| `FAKEnocaps1` | no captions, no stills |
| `FAKEnoindx1` | media files without an index: `ranges` is `false` |
| `FAKEprivat1` | `private` |
| `FAKEage0001` | `age_restricted` by YouTube's error |
| `FAKEage0002` | `age_restricted` by `age_limit` in the details |
| `FAKEmember1` | `members_only` |
| `FAKEgone001` | `unavailable` |
| `FAKEgeo0001` | `geo_blocked` |
| `FAKEdrm0001` | `drm` |
| `FAKElive001` | `live` |
| `FAKEsoon001` | `upcoming` |
| `FAKEnoh2641` | `no_supported_format` |
| `FAKEbot0001` | `bot_check`, on every try |
| `FAKEbot0002` | a bot check on the first try, success on the retry |
| `FAKErate001` | captions answer "too many requests" twice: `rate_limited` |
| `FAKEbroken1` | `extract_failed` |
| `FAKEslow001` | a video that downloads at 200 kB/s (for cancel, progress and resume tests) |
| `FAKEdrop001` | the connection breaks once in the middle; the job still ends `ready` |
| `FAKEnonet01` | `no_network` |

## 11. The fake helper (for Offcut's browser test, F6)

**The fake helper is the real helper, started with `--fake`**: the same server, checks and answers, with the fake yt-dlp and the fake YouTube inside it. It needs no network and no installed tools. Extra rules in this mode only:

- the allowed origin is given at start (`--origin <origin>`), so Offcut's test can name its own;
- `GET /v1/hello` adds `"fake": true`;
- `free_bytes` and the update state can be set at start (`--free-bytes`, `--update-state`), so the page's disk and update cards can be shown;
- a release build refuses `--fake` unless it is built with the `fake` feature. The installer's build has it off.

## 12. How v1 may change

- **Allowed:** a new field in an answer; a new optional field in a request; a new call; a new `features` name; a new error code together with a new `features` name or a new call (so an old page never meets a code it can't place). Each raises `api_minor` by one.
- **Not allowed in v1:** removing or renaming a field, a call or a code; changing a field's meaning or unit; making an optional field required; changing §2's checks.
- An old page meeting an unknown code treats it as `internal`. The page keeps a "lowest `api_minor` I need" number and shows the update card below it.
- A change that is not allowed here becomes `/v2`, served beside `/v1` for at least one helper release.
