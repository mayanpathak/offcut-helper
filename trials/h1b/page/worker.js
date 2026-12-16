// Trial B, step 4a: stream a large generated file from the local test program
// straight into the browser's private storage, written in place.
function expected(pos) {
  // The same rule as the test program: each byte depends on its position.
  const lo = pos % 4294967296;
  const hi = Math.floor(pos / 4294967296);
  return (lo ^ (lo >>> 8) ^ (lo >>> 16) ^ (lo >>> 24) ^ hi) & 255;
}

self.onmessage = async (ev) => {
  const { url, bytes } = ev.data;
  let access = null;
  try {
    const root = await navigator.storage.getDirectory();
    const handle = await root.getFileHandle("trial.bin", { create: true });
    access = await handle.createSyncAccessHandle();
    access.truncate(0);
    const began = performance.now();
    const res = await fetch(url, { headers: { "X-Helper-Trial": "1" }, cache: "no-store" });
    if (!res.ok) throw new Error("status " + res.status);
    const reader = res.body.getReader();
    let done = 0;
    let last = began;
    let lastDone = 0;
    let sample = "ok";
    for (;;) {
      const step = await reader.read();
      if (step.done) break;
      const chunk = step.value;
      // Check the first byte of each chunk against the rule (cheap, and it crosses 4 GB).
      if (chunk[0] !== expected(done)) sample = "MISMATCH at " + done;
      let written = 0;
      while (written < chunk.length) {
        written += access.write(chunk.subarray(written), { at: done + written });
      }
      done += chunk.length;
      const now = performance.now();
      if (now - last > 5000) {
        self.postMessage({ kind: "progress", done, rate: Math.round((done - lastDone) / 1e6 / ((now - last) / 1000)) });
        last = now;
        lastDone = done;
      }
    }
    access.flush();
    const size = access.getSize();
    access.close();
    access = null;
    self.postMessage({ kind: "done", done, ms: Math.round(performance.now() - began), size, sample, asked: bytes });
  } catch (e) {
    if (access) { try { access.close(); } catch (_) { /* already closed */ } }
    self.postMessage({ kind: "error", text: (e && e.name) + " " + (e && e.message) });
  }
};
