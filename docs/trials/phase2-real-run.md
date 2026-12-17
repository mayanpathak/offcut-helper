# Phase 2's real run (2026-12-17)

The debug helper, run for real on this PC (`d1`, the founder's own connection), on three of H1's videos. No link, ID or title is recorded here. Every file was checked, then deleted.

- **A**: a 37-minute talk, 720p30 and 1080p30, English automatic captions, 16 chapters.
- **B**: a 3 h 19 min podcast, 720p30 and 1080p30, English automatic captions.
- **C**: a 30-minute 60 fps video, 720p60 and 1080p60, no captions, 5 chapters.

## Details, captions, stills

| | Probe | Captions | Stills |
|---|---|---|---|
| A | 11.0 s | 0.6 s, 6,928 words, longest gap 4.7 s | 26 sheets, WebP, 0.3–0.5 s each |
| B | 7.7 s | 1.7 s, 34,786 words, longest gap 6.9 s | — |
| C | 8.1 s | none offered (as YouTube has none) | 8 sheets, WebP, 0.1–0.5 s each |

## Jobs (720p)

| Job | Time | Average / peak | Size | Files | Offcut's check (`route_probe`) |
|---|---|---|---|---|---|
| A whole | 45.6 s | 44 / 52 Mbit/s | 253 MB | 1 × 37:22, H.264 1280×720 29.97 fps + AAC, both from 0 | accepted |
| B part, 1:30:00–1:35:00 | 4.1 s | 29 / 50 Mbit/s | 15 MB | 1 × 5:04 (1:29:58 to 1:35:02, on fragment edges) | accepted |
| C three ranges of 60 s | 22.2 s | 30 / 49 Mbit/s | 83 MB | 3 × 64–67 s, 60 fps, each on fragment edges | all accepted |

For every file: the SHA-256 the helper gave matched the bytes served; a `Range` request answered `206` with the right `Content-Range`; `received` answered `204` and the job was gone after (`404`). The test page in headless Chrome took a 30-second part of A through the whole flow (details, captions, stills, download, `onFile`, plays): 3 of 3 checks.

## Found and fixed

1. **A fresh link is sometimes refused for a moment.** A file link used the instant yt-dlp hands it over answered `403` now and then; the same link worked 2 s later. The probe reads the index at that instant, so a video could be reported without `ranges` (and a part would have fallen back to the whole video at 720p). The probe now waits 1 s, then 2 s, and reads again after a `403`. Jobs already renewed their links and tried again.
2. **The probe read only the first 64 KB** looking for the index, where a job reads up to 2 MB. It now reads as a job does.
3. **A failed job said `failed` a moment before its folder was gone.** The folder now goes first.

## Real calls

About 20 details runs (3 planned; the rest found and proved fix 1) and about 0.38 GB of media, under the 0.45 GB agreed.
