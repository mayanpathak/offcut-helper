"""A stand-in for the helper, for the test page only, until H6 to H8 build the
real calls. It speaks contract v1 (docs/contract-v1.md) over 127.0.0.1 with a
short generated video; it never touches YouTube. Python standard library;
ffmpeg makes the sample files at start.

Run: python tools/mock-helper.py [--work DIR]
Links: any YouTube link works; these IDs act out a case:
  FAKEprivat1 -> private; FAKEnocaps1 -> no captions, no stills;
  FAKEslow001 -> a slow download (for cancel); FAKEbusy001 -> helper_busy.
"""
import argparse
import json
import os
import re
import secrets
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORTS = [38917, 41873, 46391]
DEV_ORIGIN = re.compile(r"^http://(localhost|127\.0\.0\.1):[0-9]{1,5}$")
LINK = re.compile(r"^(?:https?://)?(?:www\.|m\.)?(?:youtube\.com/(?:watch\?(?:.*&)?v=|shorts/|live/|embed/)|youtu\.be/)([A-Za-z0-9_-]{11})(?:[?&#].*)?$")
DURATION_MS = 20_000
STILL_MS = 2_000
LOCK = threading.Lock()
PROBES = {}
JOBS = {}
FILES = {}


def make_samples(work):
    os.makedirs(work, exist_ok=True)
    video = os.path.join(work, "sample.mp4")
    run = lambda *a: subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-y", *a], check=True)
    if not os.path.exists(video):
        run("-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=20", "-f", "lavfi", "-i",
            "sine=frequency=440:duration=20", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-profile:v", "main",
            "-c:a", "aac", "-shortest", video)
    thumb = os.path.join(work, "thumb.jpg")
    if not os.path.exists(thumb):
        run("-ss", "5", "-i", video, "-frames:v", "1", "-vf", "scale=320:180", thumb)
    for n in range(2):
        sheet = os.path.join(work, f"sheet{n}.jpg")
        if not os.path.exists(sheet):
            run("-ss", str(n * 18), "-i", video, "-vf", "fps=1/2,scale=320:180,tile=3x3", "-frames:v", "1", sheet)
    return {"video": video, "thumb": thumb, "sheets": [os.path.join(work, f"sheet{n}.jpg") for n in range(2)]}


def err(code, status, action, message):
    return status, {"error": {"code": code, "message": message, "action": action}}


def probe_answer(vid):
    pid = secrets.token_hex(16)
    bare = vid == "FAKEnocaps1"
    size = os.path.getsize(SAMPLES["video"])
    p = {
        "probe_id": pid, "video_id": vid, "title": f"Mock video {vid}", "channel": "Mock channel",
        "duration_ms": DURATION_MS, "chapters": [{"title": "All", "start_ms": 0, "end_ms": DURATION_MS}],
        "heights": [{"height": 1080, "fps": 30, "codec": "avc1", "bytes": size}, {"height": 720, "fps": 30, "codec": "avc1", "bytes": size}],
        "audio": {"language": "en", "is_original": True, "dubbed_languages": 0},
        "captions": [] if bare else [{"language": "en", "kind": "auto"}],
        "stills": not bare, "ranges": True, "thumbnail": f"/v1/probes/{pid}/thumbnail",
        "expires_at_ms": int(time.time() * 1000) + 6 * 3600 * 1000,
    }
    PROBES[pid] = {"answer": p, "slow": vid == "FAKEslow001"}
    return p


def captions_answer():
    text = "So, this is a mock caption track. It has words with their own times, and a few sentences. >> Then a second speaker talks."
    words, t = [], 500
    change = False
    for token in text.split():
        if token == ">>":
            change = True
            continue
        w = {"text": token, "start_ms": t, "end_ms": t + 400}
        if change:
            w["speaker_change"] = True
            change = False
        words.append(w)
        t += 400
    ends = sum(1 for w in words if w["text"][-1] in ".?!")
    return {
        "language": "en", "kind": "auto", "word_timed": True, "words_count": len(words),
        "sentence_ends_per_100_words": round(100 * ends / len(words), 1), "speaker_marks": 1, "tags_dropped": 0,
        "covers_ms": [words[0]["start_ms"], words[-1]["end_ms"]], "longest_gap_ms": 400, "words": words, "lines": [],
    }


def run_job(jid, slow):
    total = os.path.getsize(SAMPLES["video"])
    steps = 40 if slow else 12
    for i in range(steps + 1):
        time.sleep(0.25)
        with LOCK:
            j = JOBS.get(jid)
            if not j or j["state"] == "cancelled":
                return
            j.update(state="downloading", phase="video" if i < steps * 0.7 else "audio",
                     bytes_done=total * i // steps, bytes_total=total, speed_bps=4_700_000,
                     eta_ms=int((steps - i) * 250))
    with LOCK:
        if JOBS.get(jid, {}).get("state") == "cancelled":
            return
        JOBS[jid].update(state="joining", phase=None)
    time.sleep(0.3)
    with LOCK:
        j = JOBS.get(jid)
        if not j or j["state"] == "cancelled":
            return
        FILES[jid] = SAMPLES["video"]
        j.update(state="ready", phase=None, bytes_done=total, eta_ms=0, speed_bps=0, files=[{
            "index": 0, "path": f"/v1/jobs/{jid}/files/0", "bytes": total, "duration_ms": DURATION_MS,
            "start_ms": 0, "end_ms": DURATION_MS, "sha256": "0" * 64}])


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def origin_ok(self):
        host_ok = self.headers.get("Host") == f"127.0.0.1:{self.server.server_port}"
        origin = self.headers.get("Origin") or ""
        return host_ok and bool(DEV_ORIGIN.match(origin)), origin

    def send(self, status, body=None, ctype="application/json", extra=None):
        _, origin = self.origin_ok()
        data = b"" if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
        self.send_response(status)
        self.send_header("Access-Control-Allow-Origin", origin)
        self.send_header("Vary", "Origin")
        self.send_header("Access-Control-Expose-Headers", "Content-Length, Content-Range, Content-Type")
        self.send_header("Cross-Origin-Resource-Policy", "cross-origin")
        self.send_header("Cache-Control", "no-store")
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        if body is not None:
            self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    def refuse(self):
        self.send_response(403)
        self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()
        self.close_connection = True

    def do_OPTIONS(self):
        ok, _ = self.origin_ok()
        if not ok:
            return self.refuse()
        self.send(204, extra={"Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
                              "Access-Control-Allow-Headers": "x-offcut-helper, content-type", "Access-Control-Max-Age": "600"})

    def checked(self):
        ok, _ = self.origin_ok()
        if not ok or self.headers.get("X-Offcut-Helper") != "1":
            self.refuse()
            return False
        return True

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        try:
            return json.loads(self.rfile.read(n) or b"{}")
        except ValueError:
            return None

    def do_GET(self):
        if not self.checked():
            return
        path = self.path.split("?")[0]
        parts = path.strip("/").split("/")
        if path == "/v1/hello":
            return self.send(200, {"app": "offcut-helper", "version": "0.1.0-mock", "api": 1, "api_minor": 0,
                                   "features": ["captions", "stills", "part", "ranges"],
                                   "caps": {"max_duration_ms": 14_400_000, "max_bytes": 17_179_869_184},
                                   "free_bytes": 50_000_000_000, "tools": {"ytdlp": None, "deno": None, "ffmpeg": None},
                                   "busy": any(j["state"] in ("queued", "downloading", "joining") for j in JOBS.values()),
                                   "update": {"state": "none"}, "fake": True})
        if path == "/v1/jobs":
            with LOCK:
                return self.send(200, {"jobs": [dict(j) for j in JOBS.values() if j["state"] != "cancelled"]})
        if len(parts) >= 4 and parts[1] == "probes":
            p = PROBES.get(parts[2])
            if not p:
                return self.send(*err("not_found", 404, "none", "No such item."))
            what = parts[3]
            if what == "thumbnail":
                return self.send(200, open(SAMPLES["thumb"], "rb").read(), "image/jpeg")
            if what == "captions":
                if not p["answer"]["captions"]:
                    return self.send(*err("captions_unavailable", 404, "none", "This video has no captions in that language."))
                return self.send(200, captions_answer())
            if what == "stills" and len(parts) == 4:
                if not p["answer"]["stills"]:
                    return self.send(*err("stills_unavailable", 404, "none", "This video has no preview pictures."))
                return self.send(200, {"tile_width": 320, "tile_height": 180, "columns": 3, "rows": 3, "interval_ms": STILL_MS,
                                       "frames": DURATION_MS // STILL_MS, "sheets": 2, "format": "image/jpeg"})
            if what == "stills" and len(parts) == 5 and parts[4] in ("0", "1"):
                return self.send(200, open(SAMPLES["sheets"][int(parts[4])], "rb").read(), "image/jpeg")
        if len(parts) >= 3 and parts[1] == "jobs":
            jid = parts[2]
            with LOCK:
                j = JOBS.get(jid)
            if not j:
                return self.send(*err("not_found", 404, "none", "No such item."))
            if len(parts) == 3:
                return self.send(200, dict(j))
            if parts[3] == "events":
                return self.events(jid)
            if parts[3] == "files" and len(parts) == 5 and parts[4] == "0":
                return self.file(jid)
        return self.send(*err("not_found", 404, "none", "No such item."))

    def events(self, jid):
        _, origin = self.origin_ok()
        self.send_response(200)
        for k, v in (("Access-Control-Allow-Origin", origin), ("Vary", "Origin"), ("Content-Type", "application/x-ndjson"),
                     ("Cache-Control", "no-store"), ("Connection", "close")):
            self.send_header(k, v)
        self.end_headers()
        self.close_connection = True
        last = None
        while True:
            with LOCK:
                j = dict(JOBS.get(jid) or {"state": "cancelled"})
            line = json.dumps(j)
            if line != last:
                self.wfile.write(line.encode() + b"\n")
                self.wfile.flush()
                last = line
            if j["state"] in ("ready", "failed", "cancelled"):
                return
            time.sleep(0.1)

    def file(self, jid):
        path = FILES.get(jid)
        if not path:
            return self.send(*err("helper_busy", 409, "retry", "Not ready yet."))
        data = open(path, "rb").read()
        rng = self.headers.get("Range")
        if rng:
            m = re.match(r"^bytes=(\d+)-(\d*)$", rng)
            a = int(m.group(1))
            b = int(m.group(2)) if m.group(2) else len(data) - 1
            return self.send(206, data[a:b + 1], "video/mp4",
                             {"Content-Range": f"bytes {a}-{b}/{len(data)}", "Accept-Ranges": "bytes"})
        return self.send(200, data, "video/mp4", {"Accept-Ranges": "bytes"})

    def do_POST(self):
        if not self.checked():
            return
        body = self.body()
        path = self.path.split("?")[0]
        if body is None:
            return self.send(*err("bad_request", 400, "none", "The page sent a request the helper can't read."))
        if path == "/v1/probe":
            m = LINK.match(str(body.get("url", "")).strip())
            if not m:
                return self.send(*err("link_not_supported", 400, "pick_another", "That isn't a link to a YouTube video."))
            vid = m.group(1)
            if vid == "FAKEprivat1":
                return self.send(*err("private", 422, "pick_another", "This video is private, so it can't be fetched."))
            return self.send(200, probe_answer(vid))
        if path == "/v1/jobs":
            p = PROBES.get(body.get("probe_id"))
            if not p:
                return self.send(*err("not_found", 404, "none", "No such item."))
            if p["answer"]["video_id"] == "FAKEbusy001" or any(j["state"] in ("queued", "downloading", "joining", "ready") for j in JOBS.values()):
                return self.send(*err("helper_busy", 409, "retry", "The helper is busy with another video."))
            if "part" not in body and DURATION_MS > int(body.get("max_duration_ms", 0)):
                return self.send(*err("too_long_pick_part", 422, "pick_part", "This video is too long. Pick the part you want."))
            jid = secrets.token_hex(16)
            state = {"job_id": jid, "probe_id": body["probe_id"], "state": "queued", "phase": None, "bytes_done": 0,
                     "bytes_total": 0, "speed_bps": 0, "eta_ms": None, "height": body.get("height"), "fps": 30,
                     "codec": "avc1", "audio_language": "en", "files": [], "error": None}
            with LOCK:
                JOBS[jid] = state
            threading.Thread(target=run_job, args=(jid, p["slow"]), daemon=True).start()
            return self.send(201, state)
        m = re.match(r"^/v1/jobs/([0-9a-f]{32})/received$", path)
        if m:
            with LOCK:
                JOBS.pop(m.group(1), None)
                FILES.pop(m.group(1), None)
            return self.send(204)
        return self.send(*err("not_found", 404, "none", "No such item."))

    def do_DELETE(self):
        if not self.checked():
            return
        m = re.match(r"^/v1/jobs/([0-9a-f]{32})$", self.path)
        if m:
            with LOCK:
                j = JOBS.get(m.group(1))
                if j:
                    j.update(state="cancelled", phase=None)
                FILES.pop(m.group(1), None)
            threading.Timer(2.0, lambda: JOBS.pop(m.group(1), None)).start()
            return self.send(204)
        return self.send(*err("not_found", 404, "none", "No such item."))


def main():
    global SAMPLES
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", default=os.path.join(tempfile.gettempdir(), "offcut-helper-mock"))
    args = ap.parse_args()
    SAMPLES = make_samples(args.work)
    # Windows: never share a port another program holds.
    ThreadingHTTPServer.allow_reuse_address = False
    for port in PORTS:
        try:
            server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        except OSError:
            continue
        print(f"mock helper on 127.0.0.1:{port}", flush=True)
        server.serve_forever()
        return
    raise SystemExit("none of the three ports is free")


main()
