# Releasing Offcut Helper: the file host, the script, the checklist

Written with H16 (2026-12-17). How updates work inside the helper, and the update list's format: `docs/updates.md`. This page is what the founder (or Claude, with the founder's yes) does to put a release out, to take one back, and to look after the signing key.

## In plain words

- A release is **a handful of files on Offcut's file host** and **one small signed list** that names them. Installed helpers read the list by themselves and update.
- Everything is built on the founder's PC by one script, from the exact commit being released. Nothing is built or signed on GitHub or anywhere else.
- **Three things cannot be taken back**, so each has its own step and its own stop: signing a list with the founder's key, uploading (the files are public from that second), and replacing the public list (every installed helper obeys it).
- A bad release is not deleted. It is **withdrawn by a newer list**.

## Where the files are

Everything is under one folder of Offcut's file host (Cloudflare R2), and nothing of the helper's is anywhere else on it:

`https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1/`

| File | Name | Changes? | Told to browsers and caches |
|---|---|---|---|
| The update list | `manifest.json` | replaced at every release | `Cache-Control: no-cache`, `application/json` |
| Its signature | `manifest.json.sig` | replaced with it | `Cache-Control: no-cache`, `text/plain` |
| The helper's own program | `offcut-helper-<version>.exe` | never | `Cache-Control: public, max-age=31536000, immutable`, `application/octet-stream` |
| Deno | `deno-<version>.exe` | never | the same |
| ffmpeg | `ffmpeg-<version>.exe` | never | the same |
| The setup file (what a new user downloads) | `OffcutHelperSetup-<version>.exe` | never | the same |

- **A file with a version in its name never changes once it is public.** A change is a new version with a new name. The upload refuses to overwrite one (the host itself refuses too: the upload asks it to create the file only if the name is free).
- **Only the list and its signature are ever replaced.**
- The list also names the setup file, with its size and SHA-256 (`"setup"`). Helpers ignore that entry; it is there so that the setup's checksum stands under the founder's signature, and so that Offcut's page can find the current setup when the link box is built.
- yt-dlp is not on this host: helpers take it from yt-dlp's official releases, with yt-dlp's own signature.
- **Nothing else is ever uploaded:** no test build, no developer's build, no key, no log, no video. The upload step accepts only the six kinds of names above.

### What the public address does (Cloudflare's documentation, December 2026)

- The `r2.dev` address is the bucket's "public development URL". Cloudflare calls it rate-limited and meant for development: above "hundreds of requests a second" a caller gets `429`. A helper asks for two tiny files at most a few times a day, so this is far away; a burst of setup downloads would have to be very large to reach it.
- **It is not cached by Cloudflare.** Every download reads the file straight from the bucket, so a replaced list is seen at once (R2 promises that a reader sees the newest file immediately). The cache headers above are still stored and sent: they matter to browsers, and to a real domain if one is put in front later.
- Cost: downloads are free. The free allowance is 10 GB stored, 1 million uploads or listings and 10 million downloads a month. One release adds about 160 MB.
- **Measured at the first release (2026-12-17, `docs/trials/h17-release.md`):** from the founder's PC the address served the 57 MB setup file at 0.23 to 1.3 MB/s (78 to 252 s for the whole file) on a line that did 5.5 MB/s elsewhere at the same minute. A new user may wait one to four minutes for the setup. A domain of Offcut's own in front of the bucket would be cached and faster; it is the founder's decision.
- **It refuses Python's built-in download client by its name (`403`).** curl, browsers and the helper are answered. A script that checks the address uses curl.
- **Known limit:** a helper knows this one address. Moving to a domain of Offcut's own later needs a helper release that knows the new address, published through the old one, which must keep working for helpers that have not updated yet.

## What is on the founder's PC

| What | Where | Notes |
|---|---|---|
| The source | this repository, branch `build-v0.1` | a release is built from a commit, never from loose files |
| The three tools, pinned | `C:/Users/Mayan/offcut-helper-kit/bundle-tools/` | must match `bundle/tools.lock` byte for byte |
| Release folders | `C:/Users/Mayan/offcut-helper-kit/release/<name>/` | one per release, never reused; each has `release.txt` (the record of what was done), the source it was built from, and `bin/offcut-release.exe`: the signing tool of that very commit, which every later step uses |
| **The record of serials** | `C:/Users/Mayan/offcut-helper-kit/release/signed-serials.txt` | one line for every list the founder's key ever signed. The signing tool refuses to sign without it, and refuses a serial that is not above the last line |
| **The signing key** | `C:/Users/Mayan/offcut-helper-keys/manifest-private.txt` | two backup copies elsewhere. Opened only by `offcut-release sign` |
| The file host's four secret values | the founder's | given to the upload step only, see step 7 |

Needed programs, all already here: Rust (pinned by `rust-toolchain.toml`), Inno Setup 6, Git Bash, Windows' own `curl`, Microsoft Defender.

## A release, step by step

Run in Git Bash, from the repository. `OUT` is a new folder, for example `C:/Users/Mayan/offcut-helper-kit/release/0.1.1`.

**1. Decide the version and commit it.** The version is `version = "…"` under `[workspace.package]` in `Cargo.toml`. **It only goes up.** A helper never installs a version that is not higher than its own. Add the changelog entry. Commit. Everything below names that commit.

**2. Rehearse, if the update code or this script changed.** `tools/rehearse-release.sh` plays the whole story (release, self-update, an old list put back, a stranger's signature, a withdrawal, a yt-dlp pin) on this PC with a throwaway key, in about two minutes. The founder's key signs nothing in a rehearsal.

**3. Build.** `tools/release.sh build <commit> OUT`
- makes a clean copy of exactly that commit and builds from it, **in a build folder of its own that starts empty** (and is removed afterwards), so nothing compiled earlier for any other source or version can reach a release;
- stops unless the three tools match `bundle/tools.lock`;
- builds the installer's helper (never the test build) and the setup file;
- checks what it built: the helper refuses every test switch; its version is the commit's; the tools inside are the locked ones;
- lays the files out under their release names in `OUT/helper/v1/`;
- reads the serial of the list that is public now and the last line of the record, and writes the new list with the next serial, with every size and SHA-256 read from the files themselves;
- stops. Nothing is signed, nothing is uploaded.

What the list says beyond the files is set before the command: `MIN_VERSION=0.1.0` (the lowest helper still allowed), `BLOCKED=0.1.0,0.1.1` (withdrawn versions), `YTDLP_MIN`, `YTDLP_BLOCKED`, `YTDLP_PIN`. Example: `BLOCKED=0.1.0 tools/release.sh build abc1234 OUT`.

**4. Check the setup file for real.** Once, on the final file (it installs and removes the helper on this account; no real download):
`ONLY=A python -I tools/setup-e2e.py OUT/build/OffcutHelperSetup-<version>.exe -`
Part B of that check (an upgrade during a download) needs a fake-test setup, made by `tools/make-setup.sh <folder> --fake` **before** the release is built and never released; it is run when the installer or the helper's quit switches changed.

**5. Scan.** `tools/release.sh scan OUT` runs Microsoft Defender on the setup and on every program in it, and stops unless Defender calls each one clean in words. The verdicts go into `OUT/release.txt`. See "If antivirus flags a file" below.

**6. Sign.** Read `OUT/helper/v1/manifest.json` first: it is short, and it is exactly what every installed helper will obey. Then: `tools/release.sh sign OUT`
- checks the files against the list once more, and that the helper is the installer's build;
- signs with the founder's key and adds the serial to the record;
- checks the signature with the key built into the helper.

**The founder's key signs only a real release list.** The tool refuses a list whose files are anywhere but the real address, and refuses to sign without the record. From this moment the list is valid for ever for any helper that has not seen a newer one: that is why step 6 comes after steps 4 and 5, never before.

**7. Look at what would be sent.** `tools/release.sh plan OUT` prints every file, its size, its SHA-256 and its address, and says which are already there. It sends nothing. **This list is what the founder says yes to.**

**8. Upload.** `tools/release.sh upload OUT` is the one step that publishes. It needs the file host's four values (`ASSET_S3_ENDPOINT`, `ASSET_S3_BUCKET`, `ASSET_S3_ACCESS_KEY_ID`, `ASSET_S3_SECRET_ACCESS_KEY`) in the environment, or `HELPER_ENV_FILE=<a file of KEY=value lines>`, from which it reads those four lines only. They are never printed or written.
- It repeats every check of step 7.
- **Order:** the versioned files, then `manifest.json.sig`, then `manifest.json` last. The last one switches the release on. (For a second or two a helper can meet the new signature with the old list; it refuses the pair and asks again later. No harm is done.)
- Then it **downloads everything back** over the public address, compares each file's size and SHA-256 with the list, and checks the signature again.
- `tools/release.sh public OUT` repeats that last check at any time.

**9. See it work.** Start an installed helper of the version before; within a few seconds `hello` shows the update, and after it quits (or at once, if the page asks) it is the new version. Its log (`%LOCALAPPDATA%\OffcutHelper\logs\helper.log`) says `update_list serial=…`, `helper_ready`, `helper_replaced`.

**10. Record it.** The changelog's release entry (version, commit, serial, the files' checksums from `OUT/release.txt`). Push. The tag is the founder's word. Keep `OUT`: a later list-only release starts from it.

## Taking a release back, and holding yt-dlp

None of these builds anything. They publish **a new list for files that are already public**:

`BLOCKED=… tools/release.sh relist <the last release's folder> <a new folder>`, then steps 6 to 9 for the new folder.

| What happened | What to publish |
|---|---|
| **The newest helper is bad, and the one before was fine** | Helpers cannot go back to a lower version. Build the old code again under a new, higher version number (steps 1 to 5), and release it with the bad version in `BLOCKED`. Helpers on the bad version stop taking work, update at once and start again. |
| **The newest helper is dangerous and no fix is ready** | `relist` with the bad version in `BLOCKED`. Helpers on it refuse new downloads (`helper_outdated`: the page shows its update card) but still answer. The tool prints a NOTE that the list withdraws the very version it offers: that is meant here. Release the fix as soon as it exists; an earlier withdrawal can be lifted by a later list. |
| **An old version must go** | `relist` with it in `BLOCKED`, or with `MIN_VERSION` raised above it. |
| **A new yt-dlp breaks downloads** | `relist` with `YTDLP_BLOCKED=<that version>` (helpers keep what they have and skip it), or `YTDLP_PIN=<the last good version>` (helpers go to exactly that one, down as well as up; it is fetched from yt-dlp's official releases with yt-dlp's signature). Lift the pin with a later list once yt-dlp has fixed it: a pinned helper gets no yt-dlp updates. |
| **A list was published by mistake** | Publish the right one with a higher serial. A serial is never reused and never goes down. |

How fast this reaches people: a helper reads the list a few seconds after it starts, if its last look was more than six hours ago, and whenever the page asks for an update.

## If antivirus flags a file

- **Before a release:** step 5 stops. Do not release. Find out which file and why (yt-dlp's program is the one most often flagged by small antivirus makers, because of how it is packed). If it is Microsoft's own Defender on the helper or the setup, it would block real users: treat it as a blocker.
- **After a release, when a user reports a warning from Microsoft Defender:** send the file to Microsoft, free, with a Microsoft account, at `https://www.microsoft.com/en-us/wdsi/filesubmission`: choose "Software developer", the product "Microsoft Defender Antivirus", "Incorrectly detected as malware/malicious", attach the file, and name the detection the user saw. The answer comes by e-mail and under `https://www.microsoft.com/wdsi/submissionhistory`; a person looks at it "within a few days". **The form takes at most 50 MB**, so the helper's program and each tool fit, and the setup file (54 MB) does not: send the program inside it that was flagged.
- Microsoft has no way to ask for a check in advance, and no list of approved files. **A clean answer does not remove the blue "Windows protected your PC" box** (SmartScreen): that box is about an unsigned program nobody has seen before, not about a virus. It goes away only with the Microsoft Store version (the next job after v0.1).
- For v0.1 the founder chose: scan here, submit only if a file is flagged.

## The weekly real check

Once a week, double-click `tools/weekly-check.cmd`. It asks the installed helper for one real video's details, downloads 20 seconds of it, checks the file (with Offcut's own file check when the kit has it) and says **PASS** or **FAIL** with the contract's error code. One line is added to `C:/Users/Mayan/offcut-helper-kit/weekly/log.txt`.

- The link it uses is the first line of `C:/Users/Mayan/offcut-helper-kit/weekly/link.txt` (outside the repository). It is never shown and never written anywhere else.
- It is never run in CI: it makes one real call to YouTube from the founder's own connection.
- **FAIL with `extract_failed`, `bot_check` or `no_supported_format`** two weeks running usually means YouTube changed something. Look at yt-dlp's releases: a new one normally arrives within days and helpers take it by themselves. If the newest yt-dlp is what broke it, hold it back (the table above).
- `tools/weekly-check-test.sh` tries the script itself with the fake helper and no real call.

## The signing key

**If it is lost** (the PC and both backups): nothing breaks that day. The last list stays valid, helpers keep working, and they keep taking new yt-dlp releases by themselves (unless the last list pinned one: **never leave a pin in place longer than needed**). But the helper itself can never again be updated, withdrawn or told to hold a yt-dlp back. The way out is a new key (`offcut-release keygen`), a new helper built with the new public key, and **every user installing the new setup by hand**; the page can tell an old helper by its version and show the install card.

**If someone else may have it** (a stolen PC, a leaked backup): the key alone installs nothing, because helpers read the list only from Offcut's file host over HTTPS. The danger is the key together with write access to that host. So, at once:
1. Change the file host's secret values (Cloudflare's dashboard), so nobody else can write there.
2. Make a new key. Build a new helper version with the new public key in `keys/manifest-public.txt`.
3. Release it **signed with the old key** (the only one installed helpers believe), with every earlier version in `BLOCKED`. Helpers move to the build that believes only the new key.
4. From then on sign with the new key. Check what is public: `tools/release.sh public <the last release folder>` must say the public list is yours; if a stranger's list with a higher serial is there, publish above it.

**Never:** print the key, copy it into the repository, the kit, a chat or a cloud note, upload it, or sign a test list with it. Rehearsals make their own throwaway key.

## What the script never does

- It never signs or uploads as part of `build`. Signing and uploading are their own commands.
- It never uploads outside `helper/v1/`, never deletes anything on the host, and never replaces any file but the list and its signature.
- It never reads the signing key (only `offcut-release sign` does) and never prints the host's secret values.
- It never runs in CI. CI holds no key and no secret.
