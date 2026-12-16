# H1b — Trial B: Windows and the browser (2026-12-16/17)

What an unsigned program and a public web page really meet on this PC, measured before the helper is written. No YouTube was involved.

**What was used**
- A bare unsigned test program, `HelperTrial.exe` (394 KB, standard library only, built with the C runtime linked in): `trials/h1b/stub/`. It listens on `127.0.0.1` on three fixed ports, checks `Origin`, `Host` and a custom header, streams a generated file, and registers a link that starts it.
- A test page with a worker: `trials/h1b/page/`. It was hosted for the trial on GitHub Pages in a small public repository the founder approved, made private again afterwards (the page is offline).
- The founder's own Windows account, Chrome 159 and Edge 159, on the founder's PC (`d1`). The founder clicked and reported what Windows and the browsers showed; the page and the program logged the numbers.

**Changed from the plan, by the founder's decision:** the trial ran in the founder's own account, not a new Windows user. The new-user test with a non-English name moves to the installer prompt (H13).

## 1. Results in short

| Question | Answer |
|---|---|
| Can the user get an unsigned program from a web page and run it? | **Yes, with two warnings.** Chrome and Edge both warned on the download and offered to keep it; Windows then showed the blue SmartScreen box, and "More info → Run anyway" worked. |
| Did Defender remove or stop it? | No. |
| Can a public https page reach the program on `127.0.0.1`? | **Yes, after one browser prompt** ("Allow"), in Chrome and in Edge. |
| Are special headers needed? | **No.** The browsers sent only ordinary CORS preflights. |
| Is a special fetch option needed? | **Use `targetAddressSpace: "loopback"`.** In Chrome the first plain call failed even though "Allow" was clicked; the call with the option answered in 26 ms. In Edge the plain call worked. |
| Does the link start the program? | **Yes**, in both, after the browser's "Open Helper Trial?" box. |
| How fast does the program start? | Ready about **1.0 s** after it starts; nearly all of that was writing the link registration, which the real helper will not do at start. |
| Can 4.4 GB move from the program into the browser's private storage? | **Yes: 13 to 25 s**, every checked byte right, also past the 4 GB mark. |
| Does it cost extra disk? | Written in place: no (the file's own size). Written through a stream: about the file again while it is being written. |
| Can the page learn how much disk is free? | **No.** The browser reports a made-up figure ("used + 10 GiB"). |

## 2. Download and first run

| Step | Chrome 159 | Edge 159 |
|---|---|---|
| Download of the unsigned `.exe` | a warning; the file could be kept | a warning; the file could be kept |
| Run | SmartScreen's blue box; "More info → Run anyway" worked | (not run again) |

- So a first install has **three clicks beyond a normal download**: keep the file in the browser, "More info", "Run anyway". The install card (F4) must show all three, per browser.
- Defender did nothing. This PC does not have Smart App Control switched on, so its block (D-19) was not seen: that stays for the VM in H17.

## 3. The page reaching the program

- **Permission state** before the first call, in both browsers: `prompt`, under all three names the page tried (`loopback-network`, `local-network-access`, `local-network`).
- **Chrome:** the first plain `fetch` showed the prompt; the founder clicked "Allow"; 13.6 s after the call began it failed with `TypeError: Failed to fetch`, and no request had reached the program. The next call, with `targetAddressSpace: "loopback"`, answered in 26 ms. Later plain calls in the same tab worked.
- **Edge:** the first plain `fetch` showed the prompt and answered 3.0 s later (the click included).
- **For the client (F1) and the test page (H4):** always set `targetAddressSpace: "loopback"`, and after the permission prompt try once more before showing any card. This reverses the plan's "not needed" note [D-1 of the audit].
- **Preflights:** every call carried only `Access-Control-Request-Method` and `Access-Control-Request-Headers: x-helper-trial`. No private-network header was asked for. A closed port fails with the same `TypeError` as a refusal, so the permission state (not the error) tells "not allowed" from "not running".
- **The program's checks** (run locally before the trial): a right call 200; wrong origin, no origin, wrong `Host`, `localhost` as the host, missing custom header: all 403; preflight 204; a second start ends by itself.

## 4. Starting by link

| | Chrome | Edge |
|---|---|---|
| The browser's box | "Open Helper Trial?", then "Open" | the same |
| From the click on the page to the first answer | 12.1 s (19 polls) | 4.6 s (9 polls) |
| The program's own age at that answer | 1.46 s | 1.45 s |
| Program ready after its start | 1.01 s | 1.07 s |

- **The wait is the person, not the program.** The plan's 15 seconds of polling is too short for someone who reads the box first (12 s here): the page polls for at least 60 s, and keeps the "I installed it, try again" button after that.
- About 1 s of the program's start was three registry writes for the link. **The helper registers its link in the installer (H13), never at start**; then it is ready in well under a second.
- The link was accepted only in its exact form, and worked from the folder the browser had downloaded the program into.

## 5. A large file into the browser's private storage (Chrome)

| Run | Size | Time | Rate | Check |
|---|---|---|---|---|
| In place, from a worker (`createSyncAccessHandle`), first run | 4.4 GB | 25.2 s | 175 MB/s | size right; a byte checked in every chunk right |
| The same, second run | 4.4 GB | 13.4 s | 328 MB/s | the same |
| Through a stream (`createWritable`) | 1.0 GB | 8.8 s | 114 MB/s | size right |

- The stored file was then read as a `File`: 16 bytes at position 4,399,999,000 matched the rule exactly. Sizes and positions past 4 GB are safe on both sides.
- A second writer on the same file is refused by the browser (`NoModificationAllowedError`): one transfer at a time, as the plan has it.
- **Disk:** free space fell from 14.41 GB to 8.06 GB at the lowest point, with 5.4 GB stored: 6.35 GB used. The extra gigabyte is the stream method's working copy. **So the page writes in place from a worker** (F3), and the stored video then costs its own size and no more.
- After "delete", free space came back in full (14.53 GB).
- **The browser's own figure is useless for a free-space check:** `navigator.storage.estimate()` reported the quota as exactly "used + 10 GiB" every time (0 → 10,737 MB; 4,400 → 15,137 MB). **So the helper reports the disk's real free space**, and the page's "room on the disk" check (F2, F3) reads it from there.
- Not tested: more than 5.4 GB stored at once; a disk that fills during the transfer.

## 6. What this changes in the plan

1. **Fetch option:** `targetAddressSpace: "loopback"` on every call, and one retry after the permission prompt (§3 of the plan; F1, H4).
2. **Polling after the link:** at least 60 s (§3; F1, H4).
3. **The link is registered by the installer only** (H5, H13), not when the helper starts.
4. **`hello` also returns the free bytes of the disk that holds the user's profile** (where the browser's storage and the helper's folder normally are) (contract §4.1; H2, H3).
5. **The install card shows three steps**, per browser: keep the download, "More info", "Run anyway" (D-2's wording; F4).
6. **The page stores the video in place from a worker** (F3), never through `createWritable`.

## 7. Limits of this trial

- One PC, the founder's own account, Windows 11, Chrome 159 and Edge 159. No Windows 10, no Smart App Control, no other antivirus, no Brave: H17's VM covers the first two.
- The cause of Chrome's failed first call is not known; only the working recipe is.
- The trial's link and log folder were removed from this PC afterwards, and the repository is private. The two downloaded copies of `HelperTrial.exe` are still in the founder's Downloads folder and can be deleted.
