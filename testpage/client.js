// The page's side of contract v1 (docs/contract-v1.md). Written so Offcut's
// fitting (F1) can take it over: no UI in here.

export const PORTS = [38917, 41873, 46391];
const HEADER = { "X-Offcut-Helper": "1" };

/** An error answer from the helper (§3), or a page-only state. */
export class HelperError extends Error {
  constructor(code, message, action = "none", detail = {}, status = 0) {
    super(message);
    this.code = code;
    this.action = action;
    this.detail = detail;
    this.status = status;
  }
}

/** Options for every call (§2): the header, no cache, loopback (H1b). */
function options(extra = {}) {
  return {
    cache: "no-store",
    targetAddressSpace: "loopback",
    ...extra,
    headers: { ...HEADER, ...(extra.headers || {}) },
  };
}

/** The browser's permission to reach this computer: granted, prompt, denied or unknown. */
export async function permissionState() {
  try {
    return (await navigator.permissions.query({ name: "loopback-network" })).state;
  } catch {
    return "unknown";
  }
}

async function helloAt(port, signal) {
  const res = await fetch(`http://127.0.0.1:${port}/v1/hello`, options({ signal }));
  if (!res.ok) throw new Error(`status ${res.status}`);
  const hello = await res.json();
  if (hello.app !== "offcut-helper" || hello.api !== 1) throw new Error("not the helper");
  return { port, hello };
}

/** Asks all three ports at once (§1); the first right answer wins, or null. */
export async function find(timeoutMs = 2000) {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeoutMs);
  try {
    return await Promise.any(PORTS.map((p) => helloAt(p, abort.signal)));
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
    abort.abort();
  }
}

/** `find`, then once more: in Chrome the first call after the permission prompt can fail (H1b). */
export async function findOnceMore() {
  return (await find()) || (await find());
}

/**
 * Starts the helper by its link and waits for it (§3 of the plan): polls every
 * 500 ms for at least `waitMs`, because the person reads the browser's box first.
 */
export async function launch(waitMs = 60000, onTick = () => {}) {
  const started = performance.now();
  const link = document.createElement("a");
  link.href = "offcut-helper://start";
  link.rel = "noopener";
  link.click();
  while (performance.now() - started < waitMs) {
    await new Promise((r) => setTimeout(r, 500));
    onTick(performance.now() - started);
    const found = await find(400);
    if (found) return { ...found, ms: Math.round(performance.now() - started) };
  }
  return null;
}

/** A found helper: the contract's calls. */
export class Helper {
  constructor(port) {
    this.base = `http://127.0.0.1:${port}`;
  }

  url(path) {
    return this.base + path;
  }

  async call(method, path, body) {
    const init = { method };
    if (body !== undefined) {
      init.body = JSON.stringify(body);
      init.headers = { "Content-Type": "application/json" };
    }
    let res;
    try {
      res = await fetch(this.url(path), options(init));
    } catch {
      throw new HelperError("helper_gone", "The helper stopped answering.", "retry");
    }
    if (res.status === 204) return null;
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {
      json = null;
    }
    if (!res.ok) {
      const e = json && json.error;
      if (e) throw new HelperError(e.code, e.message, e.action, e.detail || {}, res.status);
      throw new HelperError("internal", `The helper answered ${res.status}.`, "retry", {}, res.status);
    }
    return json;
  }

  hello() { return this.call("GET", "/v1/hello"); }
  probe(url) { return this.call("POST", "/v1/probe", { url }); }
  captions(probeId, language) {
    const q = language ? `?language=${encodeURIComponent(language)}` : "";
    return this.call("GET", `/v1/probes/${probeId}/captions${q}`);
  }
  stills(probeId) { return this.call("GET", `/v1/probes/${probeId}/stills`); }
  startJob(request) { return this.call("POST", "/v1/jobs", request); }
  job(jobId) { return this.call("GET", `/v1/jobs/${jobId}`); }
  jobs() { return this.call("GET", "/v1/jobs"); }
  received(jobId) { return this.call("POST", `/v1/jobs/${jobId}/received`); }
  cancel(jobId) { return this.call("DELETE", `/v1/jobs/${jobId}`); }

  /** An image path from the helper (thumbnail, a stills sheet) as a blob: URL. */
  async imageUrl(path) {
    const res = await fetch(this.url(path), options());
    if (!res.ok) throw new HelperError("internal", `Image answered ${res.status}.`);
    return URL.createObjectURL(await res.blob());
  }

  /**
   * The job's progress stream (§7): calls `onState` with each full state and
   * resolves with the last one. A broken stream is opened again; each line is
   * a full state, so nothing is lost.
   */
  async follow(jobId, onState, signal) {
    let last = null;
    for (let attempt = 0; attempt < 20; attempt += 1) {
      try {
        const res = await fetch(this.url(`/v1/jobs/${jobId}/events`), options({ signal }));
        if (!res.ok) throw new Error(`status ${res.status}`);
        const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
        let buffer = "";
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          buffer += value;
          let at;
          while ((at = buffer.indexOf("\n")) >= 0) {
            const line = buffer.slice(0, at).trim();
            buffer = buffer.slice(at + 1);
            if (!line) continue;
            const msg = JSON.parse(line);
            if (msg.keepalive) continue;
            last = msg;
            onState(msg);
            if (["ready", "failed", "cancelled"].includes(msg.state)) return msg;
          }
        }
      } catch (e) {
        if (signal && signal.aborted) throw e;
      }
      await new Promise((r) => setTimeout(r, 1000));
    }
    if (last) return last;
    throw new HelperError("helper_gone", "Lost the helper's progress.", "retry");
  }
}

/** The page-only states (§3) as one of three cards, from the permission and `find`. */
export async function whyNotFound() {
  const state = await permissionState();
  if (state === "denied") return "permission_denied";
  return "not_running";
}
