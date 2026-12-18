# H17: the fresh machines (2026-12-18)

The tests plan §6 asks for on a PC that has never seen the helper: lines 1, 7 (network drop), 9, 10 and 11. Done in virtual machines on the founder's PC (VirtualBox 7.2.24, installed with the founder's yes), each installed from Microsoft's own image, checked against Microsoft's checksum. Videos are A, B and C (D-13); no link, ID or title is in this file. The raw results, screenshots and scripts are in the kit (`vm/`), outside the repository.

The machines were driven by keyboard and read by screenshot, with a small file server on the PC's own loopback address for scripts and results. VirtualBox's guest control did not work here: this PC runs VirtualBox on top of Windows' own virtualisation layer, which made the machines slow (a Windows install took about 2 hours), hung them at most restarts and froze them seven times. A slow machine turned out to be a useful test (see "Found and fixed").

## Windows 11 (Pro, build 26300, a new install)

As installed: Smart App Control in "evaluation" (Windows' default on a new install), Microsoft Defender on, SmartScreen on, Edge 159.

### Setup from the public address, "Run anyway" (plan §6 line 1)

| Step | Result |
|---|---|
| Download of `OffcutHelperSetup-0.1.1.exe` from the public address, inside the machine | 56,671,896 bytes in 11.9 s, checksum as published, marked by Windows as an internet download |
| Start from the Downloads folder | Windows' blue box: "Windows protected your PC", with "More info" and "Don't run" |
| "More info" | App: `OffcutHelperSetup-0.1.1.exe`, Publisher: Unknown publisher; a "Run anyway" button appears |
| "Run anyway" | The setup's own window ("Ready to Install") about 40 s later; **no admin prompt** |
| "Install" | "Offcut Helper is installed" within about a minute |

Three clicks more than a signed program needs: More info, Run anyway, Install (then Finish). Silent setup, as the page's link starts nothing by itself: exit 0 with no admin prompt in 31 to 56 s.

### The new-user check (`tools/new-user-check.ps1`)

| Who | Version | Result |
|---|---|---|
| The first user (an administrator, as Windows makes the first user) | 0.1.1 | **1 of 8 failed**: "setup started the helper and all three tools run". See "Found and fixed" |
| The same user | 0.1.2 | **11 of 11**: setup exit 0 with no admin prompt (31 s); yt-dlp 2026.12.12, Deno 2.9.9, ffmpeg 9.0.3; a real video's details in 56.4 s; a 20-second part downloaded and joined (2,746,209 bytes); the file whole, with the helper's checksum; quits when asked; starts from the link; uninstall exit 0 while running; nothing left |
| **A second user with a Hindi name, no admin rights** (plan §6 line 10), a real sign-in | 0.1.2 | **11 of 11**: the user's folder has letters outside ASCII, admin rights no; setup 56 s; details 53.5 s; the same file size, checksum right |

**Uninstall while running (plan §6 line 9):** exit 0 and nothing left (no program folder, no data folder, no link key, no process), after the silent setup and after the setup by hand.

### A network drop in the middle of a download (plan §6 line 7)

As the Hindi-named user, 0.1.2, video A whole at 720p (252 MB). The machine's network cable was pulled for 20 s, 6 s into the download (35.6 MB of 252.5 MB done), and put back.

| | |
|---|---|
| States the page saw | `downloading`, `joining`, `ready`: no error state |
| Longest time without new bytes | 35 s |
| Ready after | 116 s |
| The file | 253,352,551 bytes, HTTP 200, checksum as the helper gave, 37 min 22 s long |
| The update list during the run | list 3 read, helper 0.1.2 not taken back to 0.1.1 |
| Uninstall after | exit 0, nothing left |

### Smart App Control switched on (plan §6 line 11)

Smart App Control was switched from "evaluation" to "on" by setting its state the way Windows stores it (with admin rights; not through the Windows Security window), and the machine was restarted. Windows then reported it "On", and its own list of code rules showed the blocking rule set ("VerifiedAndReputableDesktop") as **enforced**, the evaluation one not.

| Step | Result |
|---|---|
| The copy of the setup file that had already run on this machine while Smart App Control was in evaluation | **started** (the setup's window appeared) |
| **A freshly downloaded copy of the same file**, silent | **refused**: the new-user check failed at its first line after 15.7 s |
| The same copy, started as a double-click does | Windows' box: **"Smart App Control blocked an app that may be unsafe. We blocked … OffcutHelperSetup-0.1.2.exe because we could not verify its publisher to confirm it was safe to run."** Buttons: "Okay" and "Get apps from the Store". **There is no "Run anyway".** |
| The same copy, from a console | "An Application Control policy has blocked this file." |

So on a PC with Smart App Control on, the unsigned setup cannot be installed, as the plan expected. The page's answer is the "Windows blocks this app" card (Entry 27), which the test page shows when the user says so; it was not driven inside the virtual machine (it is covered by the test page's own browser test). Until the Store version (D-19), those users drop the video file on the page instead.

## Windows 10 (Home, 22H2 build 19045, a new install)

As installed: Microsoft Defender on, SmartScreen on, Edge 159. Windows 10 has no Smart App Control. This machine froze four times in an hour at its desktop (the VirtualBox problem above), so each step was run after a fresh start.

| Step | Result |
|---|---|
| Download of `OffcutHelperSetup-0.1.2.exe` from the public address, inside the machine | 56,675,954 bytes in 32.6 s, checksum as published, marked as an internet download |
| Start from the Downloads folder | The same blue box as Windows 11: "Windows protected your PC. Microsoft Defender SmartScreen prevented an unrecognized app from starting", with "More info" and "Don't run" |
| "More info" | App: `OffcutHelperSetup-0.1.2.exe`, Publisher: Unknown publisher; "Run anyway" appears |
| "Run anyway", then "Install" | The setup's own window with **no admin prompt**; "Offcut Helper is installed" within a minute. Windows remembers the "Run anyway": a second start of the same file opens the setup at once |
| After that install | The helper runs, answers with all three tools (yt-dlp 2026.12.12, Deno 2.9.9, ffmpeg 9.0.3; ready 19 s after its start), reads **the public list 4** and finds itself current |
| Uninstall while running | exit 0; no program folder, no data folder, no link key, no process |
| **The new-user check**, 0.1.2, silent | **11 of 11**: setup exit 0 with no admin prompt (13.1 s); a real video's details in 55.3 s; a 20-second part downloaded and joined (2,746,209 bytes), checksum right; quits when asked; starts from the link; uninstall exit 0 while running; nothing left |

## Release 0.1.2 (public since 2026-12-18)

The founder saw the two new files, their sizes and why (the fix below) and said yes. Signed just before the upload; the upload ended with "public, downloaded back and the same" and "signature good".

| File under `helper/v1/` | Bytes | SHA-256 |
|---|---|---|
| `offcut-helper-0.1.2.exe` | 1,306,624 | `e9c8ccca8cc097234272cf2687d13e1e61f0c02ef29d8cb9194a3a9af2c801fc` |
| `OffcutHelperSetup-0.1.2.exe` | 56,675,954 | `9a6a870fb4518ea2c4d3264d73b09452afe7cec2371f3c4671c6ad0815094ad4` |
| `manifest.json` (**serial 4**: helper 0.1.2, lowest allowed 0.1.0, nothing withdrawn) | 1,128 | `6af8024b40600e1fcbf1ba82c6b69b94a1ae2648188b94caa4b305c416c239ac` |

Built from `70c0ee8` in its own folder; Deno 2.9.9 and ffmpeg 9.0.3 are the files already public. Microsoft Defender on the founder's PC: all five program files clean. Nothing public was changed or removed: the 0.1.0 and 0.1.1 files stay, as a published file always does.

**List 4 withdraws nothing.** List 3 had withdrawn 0.1.0 to prove a withdrawal on the real host; list 4 was built as a plain "0.1.2 is current" list, which is what the founder was shown. An installed 0.1.0 or 0.1.1 still fetches 0.1.2 by itself and becomes it when it next quits or starts (`docs/updates.md`); it is only not *forced* to. Both have the 20-second limit, so a list 5 that withdraws them is one `relist` away if the founder wants it before the page offers the helper.

## Found and fixed

1. **yt-dlp called "missing" on a slow PC** (Entry 29, `70c0ee8`, version 0.1.2). Measured on this machine: yt-dlp's version in 36.4 s on its first start and 21 s after that; Deno and ffmpeg in 0.1 to 0.3 s. The helper's limit was 20 s. With 90 s, the same machine passes every check, twice.
2. **Not the helper's:** Microsoft Defender in the machine reported five "threats", all of them my own test commands (a download-and-run line typed into the Run box, which is the "ClickFix" trick Defender looks for). None named the helper, its setup file or its tools. The tests moved to an ordinary console window and Defender said nothing more.

## Real calls on the fresh machines

| | Details calls | Downloaded |
|---|---|---|
| The two passing new-user checks | 2 | 5.5 MB |
| The network-drop run | 1 | 253 MB |
| The Windows 10 new-user check | 1 | 2.7 MB |
| **Phase 5 in all, of the 15 calls and 3 GB the founder allowed** | **8** | **about 2.48 GB** |

## Not done

- **Sleep and wake in the middle of a download** (part of plan §6 line 7): a virtual machine on this PC cannot be put to sleep and woken reliably. The network drop above exercises the same resume code; a real sleep is owed on a real PC.
- **The browser's own download warning** (Chrome and Edge, "keep this file"): the setup file was fetched inside the machines by a command and marked as an internet download, which is what makes Windows show its box. The browsers' warning was seen on a real PC in H1b.
- **The test page inside the machines** (captions and stills before the download ends, plan §6 line 3; the "Windows blocks this app" card): not driven there. Both are covered by the test page's own browser test and the real run in `h17-release.md`.
- **Smart App Control switched on through Windows Security's own switch**: its state was set directly instead (see above). Windows then enforced it, so the result stands, but the path a user takes to that state was not walked.
