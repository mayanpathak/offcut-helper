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
