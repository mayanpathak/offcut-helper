// Copies one file from the helper into the browser's private storage (OPFS),
// written in place from a worker (H1b: no extra copy on disk). Resumes from
// what is already stored, with a Range request (contract §7, `files`).

const HEADER = { "X-Offcut-Helper": "1" };

self.onmessage = async (ev) => {
  const { url, name, bytes } = ev.data;
  let access = null;
  try {
    const root = await navigator.storage.getDirectory();
    const handle = await root.getFileHandle(name, { create: true });
    access = await handle.createSyncAccessHandle();
    let at = access.getSize();
    if (at > bytes) {
      access.truncate(0);
      at = 0;
    }
    const began = performance.now();
    let tries = 0;
    while (at < bytes) {
      tries += 1;
      if (tries > 5) throw new Error("the file stopped arriving");
      const headers = { ...HEADER };
      if (at > 0) headers.Range = `bytes=${at}-`;
      let res;
      try {
        res = await fetch(url, { headers, cache: "no-store", targetAddressSpace: "loopback" });
      } catch {
        await new Promise((r) => setTimeout(r, 1000));
        continue;
      }
      if (at > 0 && res.status !== 206) throw new Error(`resume answered ${res.status}`);
      if (at === 0 && res.status !== 200) throw new Error(`file answered ${res.status}`);
      const reader = res.body.getReader();
      let lastReport = performance.now();
      try {
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          let written = 0;
          while (written < value.length) {
            written += access.write(value.subarray(written), { at: at + written });
          }
          at += value.length;
          const now = performance.now();
          if (now - lastReport > 250) {
            self.postMessage({ kind: "progress", done: at, total: bytes });
            lastReport = now;
          }
        }
      } catch {
        // The stream broke: the loop asks again from `at`.
      }
    }
    access.flush();
    const size = access.getSize();
    access.close();
    access = null;
    if (size !== bytes) throw new Error(`stored ${size} of ${bytes} bytes`);
    self.postMessage({ kind: "done", size, ms: Math.round(performance.now() - began) });
  } catch (e) {
    if (access) {
      try { access.close(); } catch { /* closed already */ }
    }
    self.postMessage({ kind: "error", text: String((e && e.message) || e) });
  }
};
