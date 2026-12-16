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
