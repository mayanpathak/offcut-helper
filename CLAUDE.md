# Offcut Helper (YouTube) — project brief

**Started 2026-12-16 by the founder.** A separate project, built and proven on its own, then fitted into Offcut like a part. **The V6.7 batch runner in `../CLAUDE.md` does not apply here**: do not run Offcut batches from this folder, and never edit `../offcut/` from this project (read it only, to check its limits).

## What it is
A small Windows tray app the user installs once. On the Offcut website the user pastes a YouTube link; the page asks the helper (on the user's own computer, over 127.0.0.1); the helper downloads the video **on the user's own connection** (never through Offcut's server), joins video and sound into one MP4, and hands the file back to the page. The page then gives it to Offcut's existing pipeline exactly as if the user had dropped the file.

## Founder's decisions (2026-12-16)
- **Windows only first.** Mac later, not now.
- **Legal:** Offcut follows Submagic and OpusClip: **any YouTube link**, no "own videos only" checkbox. The founder accepts the risk. Expected use: mostly podcasts.
- **Assembly line:** this project does not touch Offcut's code. Offcut gets one small fitting batch later (a "Paste YouTube link" box, the client, one browser test with a fake helper), behind a new flag that is off by default.
- The founder has **never built a desktop app**: explain installers, signing, tray apps and Windows prompts in plain words.

## The seam (do not drift from it)
- Offcut takes every video through `DropZone`'s `onFile(file: File)` (`../offcut/web/src/ui/components/DropZone.tsx`). The helper must produce a file that path already accepts.
- The output file must fit Offcut's input limits (check them in `../offcut/crates/offcut-types/src/source.rs` and `limits.rs` at the time): today ≤ 45 minutes (to rise to ~2.5–3 h later), long side ≤ 3840 px, ≤ 60 fps; MP4, H.264 video and AAC sound. Pick a YouTube format that already fits: no re-encode.
- Long podcasts (over 45 minutes) need separate Offcut work (estimated 18–26 prompts); not this project. Until then the user picks a part up to the limit (D-7).

## Plan
**The plan is `docs/plan.md` (consultation of 2026-12-16, decisions D-1 to D-16): read it first.** It replaces the first sketch. In short:
- zero fees;
- v1 is an **unsigned** per-user setup `.exe` (one SmartScreen "Run anyway" on first install), with the Microsoft Store later;
- no pairing token (Origin and Host checks);
- the helper runs only when needed;
- the user picks 1080p or 720p;
- for sources over the limit, the user picks a part;
- captions and smart download are in the contract;
- prompts H0–H16, then the Offcut fitting F1–F5.

The kit, outside the repo: `C:/Users/Mayan/offcut-helper-kit/`.

## Rules carried from Offcut
- **Ask before installing anything** (Rust targets, Deno, ffmpeg, yt-dlp, signing tools). Recent yt-dlp needs a JS runtime (Deno) for YouTube: re-check before deciding.
- Its own git repo here; commit on a build branch, push only when asked; one push per batch. GitHub Actions is paid above $12/month with a $5 budget: Windows runners only, tests lean, no real YouTube calls in CI (stored samples, a fake YouTube).
- Test only what is being written; source files ≤ 700 lines; never stage secrets or downloaded videos; write a changelog entry with every change.
- Machine: Windows, Git Bash; no backticks in unquoted heredocs; ffmpeg's `drawtext` crashes here; keep Rust builds small (`CARGO_INCREMENTAL=0`, check C: free space).
