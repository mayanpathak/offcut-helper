"""The setup program, tried for real on this Windows account (plan H13).

    python -I tools/setup-e2e.py <setup.exe> <fake-test setup.exe> [<route-probe.exe>]

It installs, upgrades and uninstalls Offcut Helper in the signed-in user's
own folders, so it refuses to start when a helper is already installed or
running. It leaves nothing installed. Never run in CI.

Part A, the real setup: a silent install with no admin rights; the files,
the start link, the uninstall entry and the Start-menu shortcut; the helper
started by setup, answering with its three tools; an upgrade while it runs
idle; a start through the link; an uninstall while it runs, leaving nothing.

Part B, the fake-test setup (its helper accepts `--fake`): an upgrade during
a download is refused and changes nothing; an uninstall during a download
still leaves nothing.

Part C, only with REAL_LINK set (one real details call; the link is never
printed): the real setup into a folder with non-English letters, the helper
run with a user profile that has them too, a 20-second part of the video
downloaded, joined and judged by Offcut's own route_probe.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import winreg

PORTS = (38917, 41873, 46391)
ORIGIN = "https://offcut-one.vercel.app"
APP_ID = "{1DAFEA6C-F422-4C80-890A-2B7C9175397E}_is1"
UNINSTALL_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + APP_ID
LINK_KEY = "Software\\Classes\\offcut-helper"
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
ODD = "Zoë Тест 日本"

LOCAL = os.environ["LOCALAPPDATA"]
APP = os.path.join(LOCAL, "Programs", "Offcut Helper")
DATA = os.path.join(LOCAL, "OffcutHelper")
SHORTCUT = os.path.join(os.environ["APPDATA"], "Microsoft", "Windows", "Start Menu", "Programs", "Offcut Helper.lnk")

results = []


def check(name, ok, note=""):
    results.append((name, bool(ok), note))
    print(("ok    " if ok else "FAIL  ") + name + (f"  [{note}]" if note else ""), flush=True)
    return bool(ok)


def call(port, method, path, body=None, raw=False, timeout=30):
    headers = {"Host": f"127.0.0.1:{port}", "Origin": ORIGIN, "X-Offcut-Helper": "1"}
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as answer:
            got = answer.read()
            return answer.status, (got if raw else (json.loads(got) if got else None))
    except urllib.error.HTTPError as e:
        got = e.read()
        return e.code, (json.loads(got) if got and not raw else None)
    except (urllib.error.URLError, OSError):
        return 0, None


def hello(wait_s, want_tools=True):
    """The running helper's port and hello, waiting up to `wait_s`."""
    until = time.time() + wait_s
    while True:
        for port in PORTS:
            status, h = call(port, "GET", "/v1/hello", timeout=2)
            if status == 200 and (not want_tools or all(h["tools"].get(k) for k in ("ytdlp", "deno", "ffmpeg"))):
                return port, h
        if time.time() > until:
            return None, None
        time.sleep(0.5)


def helper_pids():
    out = subprocess.run(
        ["tasklist", "/FI", "IMAGENAME eq offcut-helper.exe", "/FO", "CSV", "/NH"], capture_output=True, text=True
    ).stdout
    return sorted(int(line.split('","')[1]) for line in out.splitlines() if line.startswith('"offcut-helper.exe"'))


def reg_value(key, name):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def reg_exists(key):
    try:
        winreg.CloseKey(winreg.OpenKey(winreg.HKEY_CURRENT_USER, key))
        return True
    except OSError:
        return False


def run(args, timeout=600, env=None):
    started = time.time()
    code = subprocess.run(args, timeout=timeout, env=env).returncode
    return code, round(time.time() - started, 1)


def wait_until(test, seconds):
    until = time.time() + seconds
    while time.time() < until:
        if test():
            return True
        time.sleep(0.3)
    return test()


def nothing_left(tag, app=APP):
    gone = wait_until(lambda: not helper_pids() and not os.path.exists(app), 20)
    check(f"{tag}: the helper has quit and its program folder is gone", gone)
    check(f"{tag}: its data folder is gone", not os.path.exists(DATA))
    check(f"{tag}: the start link is gone", not reg_exists(LINK_KEY))
    check(f"{tag}: the uninstall entry is gone", not reg_exists(UNINSTALL_KEY))
    check(f"{tag}: the Start-menu shortcut is gone", not os.path.exists(SHORTCUT))


def part_a(setup):
    code, secs = run([setup, *SILENT])
    check("A: a silent install ends with 0, without admin rights", code == 0, f"{secs} s")
    names = ["offcut-helper.exe", "tools\\yt-dlp.exe", "tools\\deno.exe", "tools\\ffmpeg.exe",
             "licenses\\THIRD_PARTY_LICENSES.txt", "unins000.exe"]
    missing = [n for n in names if not os.path.isfile(os.path.join(APP, n))]
    check("A: the program, its three tools, the notices and the uninstaller are in the user's own folder", not missing,
          ", ".join(missing))
    exe = os.path.join(APP, "offcut-helper.exe")
    check("A: the start link runs the installed helper with the link as its one argument",
          reg_value(LINK_KEY + "\\shell\\open\\command", "") == f'"{exe}" "%1"' and reg_value(LINK_KEY, "URL Protocol") == "")
    check("A: Windows lists it for uninstalling, by name and version",
          reg_value(UNINSTALL_KEY, "DisplayName") == "Offcut Helper" and bool(reg_value(UNINSTALL_KEY, "DisplayVersion")),
          str(reg_value(UNINSTALL_KEY, "DisplayVersion")))
    check("A: the Start-menu shortcut is there", os.path.isfile(SHORTCUT))
    started = time.time()
    port, h = hello(40)
    check("A: setup started the helper and it found its three tools", port is not None,
          json.dumps(h["tools"]) if h else "no answer")
    if port is None:
        return
    print(f"      first hello with tools {round(time.time() - started, 1)} s after setup ended", flush=True)

    before = helper_pids()
    code, secs = run([setup, *SILENT])
    after = helper_pids()
    port, _ = hello(40)
    check("A: an upgrade while the helper runs idle: it is closed, replaced and started again",
          code == 0 and len(before) == 1 and len(after) == 1 and before != after and port is not None, f"{secs} s")

    code, _ = run([exe, "--quit"])
    check("A: --quit closes the running helper", code == 0 and wait_until(lambda: not helper_pids(), 10))
    os.startfile("offcut-helper://start")
    port, _ = hello(20, want_tools=False)
    check("A: opening offcut-helper://start starts it", port is not None)

    code, secs = run([os.path.join(APP, "unins000.exe"), *SILENT])
    check("A: a silent uninstall while the helper runs ends with 0", code == 0, f"{secs} s")
    nothing_left("A")


def part_b(fake_setup):
    code, _ = run([fake_setup, *SILENT])
    exe = os.path.join(APP, "offcut-helper.exe")
    if not check("B: the fake-test setup installs", code == 0 and os.path.isfile(exe)):
        return
    hello(20, want_tools=False)
    run([exe, "--quit"])
    wait_until(lambda: not helper_pids(), 10)
    fake = subprocess.Popen([exe, "--fake"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        port, _ = hello(20, want_tools=False)
        if not check("B: the installed helper runs with --fake", port is not None):
            return
        status, probe = call(port, "POST", "/v1/probe", {"url": "https://youtu.be/FAKEslow001"})
        status, job = call(port, "POST", "/v1/jobs", {"probe_id": (probe or {}).get("probe_id"), "height": 720,
                                                     "accept": ["avc1"], "max_duration_ms": 3600000})
        if not check("B: a slow download is running", status == 201):
            return
        job_path = "/v1/jobs/" + job["job_id"]
        stamp = os.path.getmtime(exe)
        pids = helper_pids()
        code, secs = run([fake_setup, *SILENT])
        status, state = call(port, "GET", job_path)
        check("B: an upgrade during a download is refused (setup ends with 7)", code == 7, f"exit {code}, {secs} s")
        check("B: the helper, its file and the download are untouched",
              helper_pids() == pids and os.path.getmtime(exe) == stamp and status == 200 and state["state"] == "downloading",
              (state or {}).get("state", "no answer"))
        code, secs = run([os.path.join(APP, "unins000.exe"), *SILENT])
        check("B: an uninstall during a download ends with 0", code == 0, f"{secs} s")
        nothing_left("B")
    finally:
        if fake.poll() is None:
            fake.kill()


def part_c(setup, route_probe, link, work):
    odd = os.path.join(work, ODD)
    shutil.rmtree(odd, ignore_errors=True)
    app = os.path.join(odd, "Offcut Helper")
    profile_local = os.path.join(odd, "AppData", "Local")
    for folder in (profile_local, os.path.join(odd, "AppData", "Roaming"), os.path.join(profile_local, "Temp")):
        os.makedirs(folder)
    code, _ = run([setup, *SILENT, f"/DIR={app}"])
    exe = os.path.join(app, "offcut-helper.exe")
    if not check("C: the setup installs into a folder with non-English letters", code == 0 and os.path.isfile(exe)):
        return
    hello(20, want_tools=False)
    run([exe, "--quit"])
    wait_until(lambda: not helper_pids(), 10)
    env = dict(os.environ, USERPROFILE=odd, LOCALAPPDATA=profile_local,
               APPDATA=os.path.join(odd, "AppData", "Roaming"),
               TEMP=os.path.join(profile_local, "Temp"), TMP=os.path.join(profile_local, "Temp"))
    helper = subprocess.Popen([exe], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        port, h = hello(40)
        if not check("C: with a non-English user profile the helper finds its three tools", port is not None,
                     json.dumps(h["tools"]) if h else "no answer"):
            return
        started = time.time()
        status, probe = call(port, "POST", "/v1/probe", {"url": link}, timeout=120)
        if not check("C: a real video's details arrive", status == 200,
                     f"{round(time.time() - started, 1)} s" if status == 200 else f"{status} {(probe or {}).get('code')}"):
            return
        status, job = call(port, "POST", "/v1/jobs", {"probe_id": probe["probe_id"], "height": 720, "accept": ["avc1"],
                                                     "max_duration_ms": 4 * 3600 * 1000,
                                                     "part": {"start_ms": 60000, "end_ms": 80000}})
        state = {"state": "none"}
        until = time.time() + 300
        while status == 201 and time.time() < until:
            _, state = call(port, "GET", "/v1/jobs/" + job["job_id"])
            if state["state"] in ("ready", "failed", "cancelled"):
                break
            time.sleep(1)
        if not check("C: a 20-second part is downloaded and joined", state["state"] == "ready",
                     state["state"] + " " + str((state.get("error") or {}).get("code") or "")):
            return
        file = state["files"][0]
        _, data = call(port, "GET", f"/v1/jobs/{job['job_id']}/files/0", raw=True, timeout=120)
        out = os.path.join(odd, "part.mp4")
        with open(out, "wb") as f:
            f.write(data)
        check("C: the file's bytes match the helper's SHA-256", hashlib.sha256(data).hexdigest() == file["sha256"],
              f"{len(data)} bytes, {file['duration_ms']} ms")
        if route_probe:
            judged = subprocess.run([route_probe, out], capture_output=True, text=True)
            check("C: Offcut's own route_probe accepts the file", "ACCEPTED" in judged.stdout)
        os.remove(out)
        status, _ = call(port, "POST", f"/v1/jobs/{job['job_id']}/received")
        check("C: received deletes the helper's copy", status == 204)
        check("C: the helper's data went under the non-English profile",
              os.path.isdir(os.path.join(profile_local, "OffcutHelper")))
    finally:
        code, _ = run([os.path.join(app, "unins000.exe"), *SILENT])
        if helper.poll() is None:
            helper.kill()
        check("C: the uninstall ends with 0 and the program folder is gone",
              code == 0 and wait_until(lambda: not os.path.exists(app), 20))
        shutil.rmtree(odd, ignore_errors=True)


def main():
    setup, fake_setup = sys.argv[1], sys.argv[2]
    route_probe = sys.argv[3] if len(sys.argv) > 3 else ""
    if os.path.exists(APP) or helper_pids() or reg_exists(UNINSTALL_KEY):
        print("setup-e2e: Offcut Helper is installed or running here; uninstall it first. Nothing was changed.")
        return 2
    only = os.environ.get("ONLY", "ABC")
    try:
        if "A" in only:
            part_a(setup)
        if "B" in only:
            part_b(fake_setup)
        link = os.environ.get("REAL_LINK")
        if "C" in only and link:
            part_c(setup, route_probe, link, os.environ.get("E2E_WORK", os.environ["TEMP"]))
        elif "C" in only:
            print("      part C not run: REAL_LINK is not set", flush=True)
    finally:
        # Whatever happened, leave nothing installed.
        uninstaller = os.path.join(APP, "unins000.exe")
        if os.path.isfile(uninstaller):
            run([uninstaller, *SILENT])
    failed = [name for name, ok, _ in results if not ok]
    print(f"setup-e2e: {len(results) - len(failed)} of {len(results)} checks passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
