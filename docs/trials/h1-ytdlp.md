# H1 — Trial A: yt-dlp on this PC (2026-12-16)

What the plan needed measured before any code relies on it. Everything here was run on the founder's PC (`d1`) and home line, with a separate yt-dlp copy in the kit. Scripts, logs and saved details are in `C:/Users/Mayan/offcut-helper-kit/` (`captions-check/`, `h1/`), outside the repo. No downloaded video was kept.

**Tools:** yt-dlp 2026.12.12 (checksum matched), Deno 2.9.8 and ffmpeg 9.0.2 already on this PC, and a small kit tool that judges a file with Offcut's own `route_probe` (Offcut's code read in place, nothing changed there; every routing flag on except HDR).

## 1. Results in short

| Question | Answer |
|---|---|
| Does a download arrive as a file Offcut accepts? | **Yes, 4 of 4** (H.264 + AAC in a normal MP4, no re-encode). |
| Is YouTube slowing the download? | **No.** 4.4 to 5.0 MB/s on a line that measured 4.7 MB/s. |
| How long does a whole episode take? | 3 h 19 min at 720p (544 MB): **117 s**. 37 min at 1080p (485 MB): 98 s. |
| Is there a fast way to fetch only a part? | **Yes: the helper's own range fetch.** 44 minutes out of the 3 h 19 min episode: **36 s**, accepted by Offcut. |
| Is yt-dlp's built-in part download usable? | No on the normal formats (2 minutes of video took 83 s); better on HLS formats (10 s) but not needed. |
| Does the original voice win over a dub? | **Yes**, on 6 of 6 dubbed videos (one downloaded, five checked without download). |
| Do captions arrive before the video? | **Yes.** Details in 6 to 10 s; the caption file then in about 4 s. |
| Are there still frames? | **Yes, 10 of 10** videos checked: 320×180 every 10 s (160×90 on one older video). |
| Any bot check, "too many requests" or other refusal by YouTube? | None in about 50 calls, except the second caption track (Entry 3). |

## 2. The format choice

The string, fixed for H7a (the height is the user's choice, 1080 or 720):

```
bv[vcodec^=avc1][height<=1080][protocol=https]+ba[acodec^=mp4a][protocol=https]
```

- It picked H.264 video and AAC-LC sound on 10 of 10 videos, at the highest height not above the one asked. That already covers "one step lower".
- **Original voice:** yt-dlp's own ordering puts the original language first. On the six dubbed videos (up to 20 dubbed voices each) it chose the track marked "original (default)" every time, and never the "DRC" variant.
- **60 fps:** it picks the 60 fps stream when there is one (1080p60 here); Offcut accepts it.
- AV1 as a later fallback and `no_supported_format` were not reached: every video had H.264 at 1080p and 720p.

**Sizes** (video + sound):

| Video | 1080p | 720p |
|---|---|---|
| Talk, 37 min | 0.48 GB | 0.25 GB |
| Podcasts, 82 to 165 min (6) | 0.63 to 1.29 GB | 0.22 to 0.46 GB |
| Podcast, 199 min | 1.99 GB | 0.54 GB |
| Gameplay, 30 min, 60 fps | 1.20 GB | 0.71 GB (60 fps) |

## 3. The four real downloads

| Case | File | Time | Speed | Disk peak | Offcut's long page |
|---|---|---|---|---|---|
| A: 37 min, 1080p | 485 MB | 98 s | 5.0 MB/s | (missed by the sampler) | **accepted** |
| B: 3 h 19 min, 720p | 544 MB | 117 s | 4.6 MB/s | 1.97 × the file | refused for length only; a 44-min part of it **accepted** |
| C: 30 min, 1080p 60 fps | 1,196 MB | 266 s | 4.5 MB/s | 2.00 × | **accepted** |
| D: 100 min, 720p, 13 dubs | 344 MB | 80 s | 4.3 MB/s | 1.80 × | refused for length only; original English voice |

- Times are end to end: yt-dlp's start, both streams, the join. No HTTP error in any run.
- The disk peak is twice the file (the two streams plus the joined file), inside the plan's 2.2 × rule.
- **yt-dlp's own join adds `-movflags +faststart`**, which the plan rules out (a second rewrite for nothing). So the helper asks yt-dlp for the two streams and joins them itself.
- Some outputs carry the sound's language tag as `und`. Offcut does not read it.

## 4. A part of a long video (D-7, D-9)

Asked: 44 minutes from 1:30:00 of the 3 h 19 min episode, 720p with sound.

| Method | Time | Result |
|---|---|---|
| (ii) **The helper's own range fetch** | **33.5 s** fetch + 1.9 s join | 126 MB, a normal MP4, starts on a keyframe, sound within 9 ms of the picture; **accepted** by Offcut |
| (iii) Whole video, then cut | 117 s download + 1.3 s cut | 126 MB; **accepted** |
| (i) yt-dlp's sections, normal formats | 83 s for a 2-minute section | about 77 kB/s: a 44-minute part would take about half an hour |
| (i) yt-dlp's sections, HLS formats | 10 s for a 2-minute section | works, but at a higher bitrate and through ffmpeg; not needed |

How method (ii) works:
1. YouTube's video and sound files each begin with their own index (a `sidx` box inside the first 2 MB) listing every fragment's time and byte position: about 5.4 s per video fragment, 10 s per sound fragment.
2. The helper reads the index (1.2 to 1.4 s), then asks for exactly the bytes of the fragments that cover the wanted time, in pieces of at most 10 MB. That ran at the line's full speed (4.4 MB/s).
3. It writes the file's opening bytes plus those fragments, and ffmpeg copies the two streams into one normal MP4, trimming the sound to the picture's first frame.

Consequences:
- **A fast part method is proven.** D-7's fallback (the whole video at 720p, then cut) is kept only for a video whose files have no index.
- The cut lands on a fragment edge: the part started 1.6 s before the time asked.
- **Smart sections (D-9, H9b) are possible** by the same method: several ranges in one job.
- Two ffmpeg ways of joining failed before the working one (seeking inside the fetched fragments; keeping the original clock). The working recipe: copy each stream once so its clock starts at zero, then join with the sound trimmed by the difference of the two start times. Recorded so H9a does not repeat the failures.

## 5. Captions and stills

- **Time from link to captions:** the details take 6 to 10 s (of which yt-dlp's own start is 3.5 to 4 s, measured three times). The details already contain the caption file's link; fetching it directly took 3.8 s for a 3 h 19 min episode (3.9 MB), with no second yt-dlp start.
- **One track only** (Entry 3): the second track of a run got "too many requests" on 5 of 11 runs.
- **Word mistakes, first number:** on one 165-minute episode that has both, YouTube's automatic words differ from the creator's own captions in **7.3% of words** (worst 5-minute stretch 10.7%). The count includes "um" and "uh" that the creator left out, so the real mistakes are fewer. One episode only: the pass mark for Offcut's filter (D-27) still needs the comparison against Offcut's own transcription.
- **Stills:** every video offers "storyboard" sheets as WebP images. The largest size is 320×180 per frame, nine frames a sheet (960×540, 26 to 42 KB, under 1 s to fetch), one frame every 10 s. One older video offered 160×90 at most. A 3 h 19 min episode has 133 sheets; the page needs only the sheets of the moments shown.

## 6. Refusal signals (for H6's error map)

| Case | What yt-dlp gives |
|---|---|
| Private | exit 1, `Private video. If the owner of this video has granted you access, please sign in.` |
| Age-restricted | either exit 1, `Sign in to confirm your age.`, or **success with `age_limit=18` and `availability=needs_auth`**: the helper must refuse on the field too |
| Removed by YouTube | exit 1, `This video has been removed for violating YouTube's policy on …` |
| Does not exist, bad ID | exit 1, `This video is unavailable` |
| Live now | success with `live_status=is_live`, no duration: refuse on the field |
| A finished live stream without a recording | exit 1, `This live stream recording is not available.` |
| Unlisted | success with `availability=unlisted`: allowed, like a public video |

- A refusal answers in 5 to 8 s.
- **Not captured** (no example link found without signing in): members-only, upcoming, blocked by country, DRM. yt-dlp reports them in the same two fields (`availability`: `subscriber_only`, `premium_only`; `live_status`: `is_upcoming`) or as an error text. H6 maps the fields first, and treats any unknown error text as `unavailable` with the code reported (D-13).
- **Bot check:** did not occur, so its text is not recorded.

## 7. Other measurements

- **yt-dlp's start:** 3.5 to 4.1 s for the bare program (it unpacks itself on each start). Every yt-dlp call pays this, so the helper makes one call per video (the details) and fetches captions, stills and ranges itself.
- **Flags the plan names exist** in this version: `--ignore-config`, `--no-plugin-dirs`, `--js-runtimes`, `--no-remote-components`, `--cache-dir`, `--load-info-json`. Deno solved YouTube's script challenge on every run; no warning was printed.
- **Signature files:** `SHA2-256SUMS.sig` and `SHA2-512SUMS.sig` are published with each release (566 bytes each): OpenPGP, RSA with SHA-512, key `57CF65933B5A7581`. H14 needs an OpenPGP check for it.
- **Links in the details expire** after some hours and belong to this connection. A job that outlives them asks yt-dlp for the details again (the plan's resume rule).

## 8. What this changes in the plan

1. **D-7, D-9, H9a, H9b:** the part and the smart sections use the helper's own range fetch at the user's chosen height. Whole-at-720p-then-cut remains only as the fallback for a file without an index.
2. **The helper joins the streams itself** (no `faststart`); yt-dlp is not asked to merge.
3. **One yt-dlp call per video.** Captions, stills and ranges are fetched by the helper from the links in the details.
4. **The format string** above is fixed for H7a.
5. **Age-restricted and live** are refused from the details' fields, not only from error texts.
6. **For Offcut's Link to Shorts plan (§8 of the plan):** fetching only the ticked moments is now possible in seconds each, instead of the whole video. Whether the page uses it is that version's decision.

## 9. Limits of this trial

- One PC, one home line (38 Mbit/s), one evening, about 50 calls. No slow line, no VPN, no second country.
- Whether the helper should fetch **whole** videos itself too, or leave them to yt-dlp's downloader, is decided in H2: the range fetch ran as fast as yt-dlp, but yt-dlp's downloader has years of handling YouTube's changes.
- The index method depends on YouTube keeping `sidx` in its files. All four files checked had it.
