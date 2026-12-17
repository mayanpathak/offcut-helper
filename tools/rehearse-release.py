"""The release, update, withdraw and pin story, rehearsed on this computer (plan H16).

    python -I tools/rehearse-release.py <old helper.exe> <new helper.exe> <offcut-release.exe>
                                        <tools folder> [<older yt-dlp folder>]

Nothing real is touched: the "file host" is a small site on 127.0.0.1, the
lists are signed with a key made here and thrown away (the founder's key
signs nothing in a rehearsal), and the helpers are a developer's builds,
which look for updates only where they are told (`--update-base`,
`--update-key`). Each helper copy runs from its own folder with its own data
folder, on its own port, under its own lock name. No YouTube call is made.

The two helpers are the same program built with two version numbers
(tools/rehearse-release.sh builds them). The lists are written, checked and
signed by the same `offcut-release` commands the real release uses.

yt-dlp is believed only with yt-dlp's own signature, so the pretend
"official releases" serve yt-dlp's real checksum file and signature (kept in
crates/helper-core/tests/samples/update) and the real program from the
tools folder. <older yt-dlp folder>, if given, holds an older real release
(`<version>/SHA2-256SUMS`, `SHA2-256SUMS.sig`, `yt-dlp.exe`) for the pin.
"""

import http.server
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

ORIGIN = "https://offcut-one.vercel.app"
REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SAMPLES = os.path.join(REPO, "crates", "helper-core", "tests", "samples", "update")

old_exe, new_exe, tool, tools_dir = sys.argv[1:5]
older_dir = sys.argv[5] if len(sys.argv) > 5 else None

results = []


def check(what, ok, detail=""):
    results.append(bool(ok))
    print(("ok    " if ok else "FAIL  ") + what + (f"  [{detail}]" if detail and not ok else ""), flush=True)
    return bool(ok)


def lock(key):
    with open(os.path.join(REPO, "bundle", "tools.lock"), encoding="utf-8") as f:
        for line in f:
            if line.startswith(key + " "):
                return line.split(" ", 1)[1].strip()
    raise SystemExit(f"bundle/tools.lock has no {key}")


def version_of(exe):
    out = subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command", f"(Get-Item '{exe}').VersionInfo.ProductVersion"],
        capture_output=True, text=True).stdout.strip()
    return ".".join(out.split(".")[:3])


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def run(args, env=None):
    done = subprocess.run(args, capture_output=True, text=True, env=env)
    return done.returncode, (done.stdout + done.stderr).strip()


OLD, NEW = version_of(old_exe), version_of(new_exe)
DENO, FFMPEG, YTDLP = lock("deno_version"), lock("ffmpeg_version"), lock("ytdlp_version")
if not OLD or not NEW or OLD == NEW:
    raise SystemExit(f"the two helpers must be two versions (got {OLD!r} and {NEW!r})")

work = tempfile.mkdtemp(prefix="offcut-rehearsal-")
site = os.path.join(work, "site")
files = os.path.join(site, "helper", "v1")
os.makedirs(files)
SITE_PORT = free_port()
BASE = f"http://127.0.0.1:{SITE_PORT}/helper/v1"
newest_ytdlp = [YTDLP]


class Site(http.server.BaseHTTPRequestHandler):
    """The pretend file host, with the pretend yt-dlp releases under it."""

    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path == "/helper/v1/yt-dlp/latest":
            self.send_response(302)
            self.send_header("Location", f"{BASE}/yt-dlp/tag/{newest_ytdlp[0]}")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        path = os.path.normpath(os.path.join(site, self.path.lstrip("/")))
        if not path.startswith(site) or not os.path.isfile(path):
            self.send_response(404)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        name = os.path.basename(path)
        self.send_response(200)
        self.send_header("Content-Length", str(os.path.getsize(path)))
        # As the real host is told to answer (docs/releasing.md).
        fixed = name not in ("manifest.json", "manifest.json.sig")
        self.send_header("Cache-Control", "public, max-age=31536000, immutable" if fixed else "no-cache")
        self.end_headers()
        with open(path, "rb") as f:
            shutil.copyfileobj(f, self.wfile)


server = http.server.ThreadingHTTPServer(("127.0.0.1", SITE_PORT), Site)
threading.Thread(target=server.serve_forever, daemon=True).start()

# The release files under their release names, and yt-dlp's real release.
shutil.copy(old_exe, os.path.join(files, f"offcut-helper-{OLD}.exe"))
shutil.copy(new_exe, os.path.join(files, f"offcut-helper-{NEW}.exe"))
shutil.copy(os.path.join(tools_dir, "deno.exe"), os.path.join(files, f"deno-{DENO}.exe"))
shutil.copy(os.path.join(tools_dir, "ffmpeg.exe"), os.path.join(files, f"ffmpeg-{FFMPEG}.exe"))
release = os.path.join(files, "yt-dlp", "download", YTDLP)
os.makedirs(release)
for name in ("SHA2-256SUMS", "SHA2-256SUMS.sig"):
    shutil.copy(os.path.join(SAMPLES, name), release)
shutil.copy(os.path.join(tools_dir, "yt-dlp.exe"), release)
OLDER = None
if older_dir:
    OLDER = sorted(os.listdir(older_dir))[0]
    shutil.copytree(os.path.join(older_dir, OLDER), os.path.join(files, "yt-dlp", "download", OLDER))

# A key for this rehearsal only, and a second one that is nobody's.
key, other_key = os.path.join(work, "key.txt"), os.path.join(work, "other.txt")
record = os.path.join(work, "signed-serials.txt")
code, PUBLIC = run([tool, "keygen", key])
check("a throwaway key is made (the founder's key is not used)", code == 0 and len(PUBLIC) == 64)
run([tool, "keygen", other_key])


def write_list(serial, blocked=(), pin=None, signer=key):
    """One list, by the release's own commands. Returns its folder, or None."""
    out = os.path.join(work, "lists", f"{serial}-{os.path.basename(signer)}")
    os.makedirs(out)
    path = os.path.join(out, "manifest.json")
    args = [tool, "list", files, path, "--serial", str(serial), "--base", BASE, "--helper", NEW,
            "--min-version", OLD, "--deno", DENO, "--ffmpeg", FFMPEG]
    if serial == 1:
        args[args.index("--helper") + 1] = OLD
    if blocked:
        args += ["--blocked", ",".join(blocked)]
    if pin:
        args += ["--ytdlp-pin", pin]
    code, said = run(args)
    if code != 0:
        return None, said
    code, said2 = run([tool, "check", path, files])
    if code != 0:
        return None, said2
    signing = [tool, "sign", path, signer] + ([record] if signer == key else [])
    code, said3 = run(signing)
    if code != 0:
        return None, said3
    return out, said


def put(folder):
    """Onto the site as the real upload does it: the signature, then the list."""
    for name in ("manifest.json.sig", "manifest.json"):
        shutil.copy(os.path.join(folder, name), os.path.join(files, name + ".new"))
        os.replace(os.path.join(files, name + ".new"), os.path.join(files, name))


def publish(serial, what, **kw):
    folder, said = write_list(serial, **kw)
    if check(f"list {serial} is written, checked and signed: {what}", folder is not None, said):
        put(folder)
    return folder, said


class Copy:
    """One installed helper: its own folder, data folder, port and lock."""

    def __init__(self, name, exe, tools):
        self.name = name
        self.dir = os.path.join(work, name)
        os.makedirs(os.path.join(self.dir, "tools"))
        self.exe = os.path.join(self.dir, "offcut-helper.exe")
        shutil.copy(exe, self.exe)
        for t in tools:
            shutil.copy(os.path.join(tools_dir, t), os.path.join(self.dir, "tools", t))
        self.port = free_port()
        self.lock = f"OffcutHelperRehearsal-{os.getpid()}-{name}"
        self.env = dict(os.environ, LOCALAPPDATA=os.path.join(work, name + "-data"))
        for var in ("OFFCUT_HELPER_YTDLP", "OFFCUT_HELPER_DENO", "OFFCUT_HELPER_FFMPEG"):
            self.env.pop(var, None)
        # Only the folder's own tools: nothing from this PC's PATH.
        self.env["PATH"] = os.path.join(os.environ.get("SystemRoot", "C:\\Windows"), "System32")

    def start(self):
        subprocess.Popen(
            [self.exe, "--no-tray", "--idle-seconds", "900", "--port", str(self.port),
             "--instance", self.lock, "--update-base", BASE, "--update-key", PUBLIC],
            env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def call(self, method, path, body=None):
        headers = {"Host": f"127.0.0.1:{self.port}", "Origin": ORIGIN, "X-Offcut-Helper": "1"}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", data=data, method=method, headers=headers)
        try:
            with urllib.request.urlopen(request, timeout=10) as answer:
                got = answer.read()
                return answer.status, (json.loads(got) if got else None)
        except urllib.error.HTTPError as e:
            got = e.read()
            return e.code, (json.loads(got) if got else None)
        except (urllib.error.URLError, OSError, ValueError):
            return 0, None

    def hello(self):
        status, body = self.call("GET", "/v1/hello")
        return body if status == 200 else None

    def until(self, test, limit):
        """Waits until the helper's `hello` passes `test`; the last answer."""
        end = time.time() + limit
        last = None
        while time.time() < end:
            last = self.hello()
            if last and test(last):
                return last
            time.sleep(0.5)
        return last if last and test(last) else None

    def asked(self, test, limit=60):
        """`POST /v1/update`, then waits as the page does."""
        status, _ = self.call("POST", "/v1/update")
        if status != 202:
            return None
        time.sleep(1)
        return self.until(lambda h: h["update"]["state"] not in ("available", "downloading") and test(h), limit)

    def refused(self):
        """Does the helper refuse new work as outdated? (No link is looked up.)"""
        status, body = self.call("POST", "/v1/probe", {"url": "https://example.com/"})
        return status == 426 and (body or {}).get("error", {}).get("code") == "helper_outdated"

    def quit(self):
        code, _ = run([self.exe, "--quit", "--instance", self.lock], env=self.env)
        end = time.time() + 20
        while time.time() < end and self.hello():
            time.sleep(0.5)
        return code == 0 and not self.hello()


def tools_are(h, ytdlp=None):
    t = h.get("tools") or {}
    return t.get("ytdlp") == (ytdlp or YTDLP) and t.get("deno") == DENO and t.get("ffmpeg") == FFMPEG


a = b = None
try:
    # 1. The first release. A helper that has lost two tools gets them back.
    publish(1, f"the first release, helper {OLD}")
    a = Copy("a", old_exe, ["deno.exe"])
    a.start()
    h = a.until(lambda h: tools_are(h), 180)
    check(f"an installed {OLD} finds list 1, keeps its version and says there is no update",
          h and h["version"] == OLD and h["update"]["state"] == "none", h and h.get("update"))
    check("a missing ffmpeg came from the list's file; a missing yt-dlp came with yt-dlp's own signature",
          h is not None and os.path.isfile(os.path.join(a.dir, "tools", "ffmpeg.exe"))
          and os.path.isfile(os.path.join(a.dir, "tools", "yt-dlp.exe")), h and h.get("tools"))

    # 2. A newer helper is released; the page asks for it.
    publish(2, f"helper {NEW} is released")
    status, _ = a.call("POST", "/v1/update")
    h = a.until(lambda h: h["version"] == NEW, 120)
    check(f"asked by the page, {OLD} replaces itself and answers as {NEW} on the same port",
          status == 202 and h is not None, h and h.get("version"))
    gone = a.until(lambda _: not os.path.exists(os.path.join(a.dir, "offcut-helper.old.exe")), 15)
    check("the old program file is swept away", gone is not None)

    # 3. An old list put back by someone else is not believed.
    put(os.path.join(work, "lists", "1-key.txt"))
    h = a.asked(lambda h: h["update"]["state"] == "failed")
    check("list 1 put back on the host is refused (a serial never goes down)", h and h["version"] == NEW, h and h.get("update"))
    put(os.path.join(work, "lists", "2-key.txt"))
    h = a.asked(lambda h: h["update"]["state"] == "none")
    check("with list 2 back, all is well again", h is not None)

    # 4. A list signed by another key is not believed.
    stranger, said = write_list(3, blocked=[NEW], signer=other_key)
    if check("a list signed with another key can be made (for the test)", stranger is not None, said):
        put(stranger)
        h = a.asked(lambda h: h["update"]["state"] == "failed")
        check("a list with a stranger's signature is refused, and the helper works on",
              h and h["version"] == NEW and not a.refused(), h and h.get("update"))

    # 5. The old version is withdrawn. A copy still on it updates unasked.
    publish(3, f"{OLD} is withdrawn; {NEW} is offered", blocked=[OLD])
    b = Copy("b", old_exe, ["deno.exe", "ffmpeg.exe", "yt-dlp.exe"])
    b.start()
    h = b.until(lambda h: h["version"] == NEW, 120)
    check(f"a withdrawn {OLD}, started fresh, updates itself unasked and answers as {NEW}", h is not None, h and h.get("version"))
    h = a.asked(lambda h: h["update"]["state"] == "none")
    check(f"the copy already on {NEW} stays as it is and takes new work", h is not None and not a.refused())

    # 6. A bad release with no fix yet: withdrawn, nothing newer to go to.
    folder, said = publish(4, f"{NEW} is withdrawn with nothing newer", blocked=[OLD, NEW])
    check("the release tool says so when a list withdraws the version it offers", "withdraws the version it offers" in (said or ""), said)
    h = a.asked(lambda h: h["update"]["state"] == "failed")
    check(f"a withdrawn {NEW} with nothing newer: refuses new work (helper_outdated), still answers, the page is told",
          h is not None and a.refused(), h and h.get("update"))

    # 7. The withdrawal is taken back by a later list.
    publish(5, f"{NEW} is allowed again", blocked=[OLD])
    h = a.asked(lambda h: h["update"]["state"] == "none")
    check(f"with list 5, {NEW} takes new work again", h is not None and not a.refused())

    # 8. yt-dlp held at an older version, then let go.
    if OLDER:
        publish(6, f"yt-dlp pinned to {OLDER}", blocked=[OLD], pin=OLDER)
        a.call("POST", "/v1/update")
        h = a.until(lambda h: tools_are(h, OLDER), 120)
        check(f"a pin takes yt-dlp down to {OLDER}, with that release's own signature", h is not None, h and h.get("tools"))
        publish(7, "the pin is lifted", blocked=[OLD])
        a.call("POST", "/v1/update")
        h = a.until(lambda h: tools_are(h), 120)
        check(f"without the pin yt-dlp goes back up to {YTDLP}", h is not None, h and h.get("tools"))
    else:
        print("skip  the yt-dlp pin (no older release folder was given)", flush=True)

    # 9. The record of serials.
    last = 7 if OLDER else 5
    out = os.path.join(work, "lists", "again")
    os.makedirs(out)
    path = os.path.join(out, "manifest.json")
    run([tool, "list", files, path, "--serial", str(last), "--base", BASE, "--helper", NEW,
         "--min-version", OLD, "--deno", DENO, "--ffmpeg", FFMPEG])
    code, said = run([tool, "sign", path, key, record])
    check("the same serial is not signed a second time", code == 1 and "never signed twice" in said and not os.path.exists(path + ".sig"), said)
    with open(record, encoding="utf-8") as f:
        kept = [line for line in f if line.startswith("serial=")]
    check(f"the record holds every serial signed ({last} lines)", len(kept) == last, len(kept))
finally:
    for copy in (a, b):
        if copy is not None:
            ok = copy.quit()
            check(f"copy {copy.name} quits when asked", ok)
    server.shutdown()
    shutil.rmtree(work, ignore_errors=True)

print(f"\n{sum(results)} of {len(results)} passed")
sys.exit(0 if all(results) else 1)
