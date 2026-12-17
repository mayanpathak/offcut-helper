// The test page's flow, in the order of plan D-25: details, captions and
// stills first; the download beside them; then the file into OPFS and on to
// `onFile`, the stand-in for Offcut's DropZone.

import { Helper, HelperError, findOnceMore, launch, permissionState, whyNotFound } from "./client.js";

const $ = (id) => document.getElementById(id);
const STORED = "link-video.mp4";
let helper = null;
let running = null;

function log(text) {
  const line = `${new Date().toISOString().slice(11, 23)} ${text}`;
  $("log").textContent += line + "\n";
}

function show(id, on = true) { $(id).hidden = !on; }

function card(kind) {
  const cards = {
    permission_denied: ["Allow access", "This browser blocks the page from reaching apps on this computer. Allow it in the site settings (the icon left of the address), then try again."],
    not_running: ["Install Offcut Helper", "The helper isn't running or isn't installed. Download the setup file; when the browser warns, keep it; when Windows says it protected your PC, click \"More info\" then \"Run anyway\". Then press \"Find the helper\"."],
    blocked: ["Windows blocks this app", "Windows blocked the helper on this PC. Drop the video file into Offcut instead."],
  };
  const [title, text] = cards[kind];
  $("card-title").textContent = title;
  $("card-text").textContent = text;
  // Only the install card asks: a blocked setup looks like "not installed" to the page.
  show("blocked-ask", kind === "not_running");
  show("card");
  log(`card: ${kind}`);
}

function fail(e) {
  const err = e instanceof HelperError ? e : new HelperError("internal", String(e && e.message || e), "retry");
  $("error").textContent = `${err.message}  [${err.code}; offer: ${err.action}]`;
  $("error").dataset.code = err.code;
  show("error");
  log(`error: ${err.code} (${err.action})`);
}

function mb(bytes) { return `${(bytes / 1e6).toFixed(1)} MB`; }
function clock(ms) {
  const s = Math.round(ms / 1000);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
  return (h ? `${h}:${String(m).padStart(2, "0")}` : `${m}`) + `:${String(r).padStart(2, "0")}`;
}
function parseClock(text) {
  if (!text.trim()) return null;
  const parts = text.trim().split(":").map(Number);
  if (parts.some((n) => !Number.isFinite(n) || n < 0)) return NaN;
  return parts.reduce((acc, n) => acc * 60 + n, 0) * 1000;
}

async function connect(found) {
  helper = new Helper(found.port);
  const h = found.hello;
  $("helper-status").textContent = `Found on port ${found.port}: version ${h.version}, api ${h.api}.${h.api_minor}, features [${h.features.join(", ")}], ${(h.free_bytes / 1e9).toFixed(1)} GB free${h.fake ? ", fake mode" : ""}.`;
  show("card", false);
  log(`helper: port ${found.port}, version ${h.version}`);
  await reattach();
}

async function findHelper() {
  log(`permission: ${await permissionState()}`);
  const found = await findOnceMore();
  if (found) return connect(found);
  $("helper-status").textContent = "Not found.";
  card(await whyNotFound());
}

async function startByLink() {
  $("helper-status").textContent = "Starting… (answer the browser's box)";
  const found = await launch(60000);
  if (found) {
    log(`launch: answered after ${found.ms} ms`);
    return connect(found);
  }
  $("helper-status").textContent = "It didn't start.";
  card(await whyNotFound());
}

/** After a reload: a job the helper still holds is followed again. */
async function reattach() {
  try {
    const { jobs } = await helper.jobs();
    const job = jobs.find((j) => !["failed", "cancelled"].includes(j.state));
    if (job) {
      log(`reattach: job in state ${job.state}`);
      await followAndStore(job.job_id);
    }
  } catch (e) {
    if (!(e instanceof HelperError && e.code === "not_supported")) log(`reattach: ${e.code || e}`);
  }
}

async function details(probe) {
  $("meta").innerHTML = "";
  const lines = [
    `Title: ${probe.title}`,
    `Channel: ${probe.channel}`,
    `Length: ${clock(probe.duration_ms)}`,
    `Heights: ${probe.heights.map((h) => `${h.height}p${h.fps} (${mb(h.bytes)})`).join(", ")}`,
    `Sound: ${probe.audio.language || "?"}${probe.audio.is_original ? " (original)" : ""}, ${probe.audio.dubbed_languages} dubs passed over`,
    `Chapters: ${probe.chapters.length}; captions: ${probe.captions.map((c) => `${c.language} ${c.kind}`).join(", ") || "none"}; stills: ${probe.stills}; ranges: ${probe.ranges}`,
  ];
  for (const l of lines) {
    const div = document.createElement("div");
    div.textContent = l;
    $("meta").appendChild(div);
  }
  show("details");
  helper.imageUrl(probe.thumbnail).then((u) => { $("thumb").src = u; }).catch(() => log("thumbnail: none"));
}

async function captions(probe) {
  if (!probe.captions.length) { log("captions: none offered"); return; }
  try {
    const c = await helper.captions(probe.probe_id, probe.captions[0].language);
    $("cap-meta").textContent = `${c.kind}, ${c.word_timed ? "word-timed" : "line-timed"}, ${c.words_count} words, ${c.sentence_ends_per_100_words} sentence ends per 100 words, ${c.speaker_marks} speaker marks, ${c.tags_dropped} tags dropped, longest gap ${Math.round(c.longest_gap_ms / 1000)} s`;
    const text = c.word_timed ? c.words.slice(0, 60).map((w) => w.text).join(" ") : c.lines.slice(0, 6).map((l) => l.text).join(" / ");
    $("cap-words").textContent = text + " …";
    show("captions");
    log(`captions: ${c.kind}, ${c.words_count} words`);
  } catch (e) {
    log(`captions: ${e.code || e}`);
  }
}

/** Cuts one tile out of a stills sheet (contract §6). */
async function stills(probe) {
  if (!probe.stills) { log("stills: none offered"); return; }
  try {
    const g = await helper.stills(probe.probe_id);
    const per = g.columns * g.rows;
    const picks = [0.1, 0.25, 0.4, 0.55, 0.7, 0.85].map((f) => Math.floor(probe.duration_ms * f));
    const sheets = new Map();
    $("stills").innerHTML = "";
    for (const t of picks) {
      const k = Math.min(Math.floor(t / g.interval_ms), g.frames - 1);
      const n = Math.floor(k / per), pos = k % per;
      if (!sheets.has(n)) sheets.set(n, helper.imageUrl(`/v1/probes/${probe.probe_id}/stills/${n}`).then(load));
      const img = await sheets.get(n);
      const canvas = document.createElement("canvas");
      canvas.width = g.tile_width;
      canvas.height = g.tile_height;
      canvas.getContext("2d").drawImage(img, (pos % g.columns) * g.tile_width, Math.floor(pos / g.columns) * g.tile_height, g.tile_width, g.tile_height, 0, 0, g.tile_width, g.tile_height);
      const fig = document.createElement("figure");
      const cap = document.createElement("figcaption");
      cap.textContent = `Moment at ${clock(k * g.interval_ms)}`;
      fig.append(canvas, cap);
      $("stills").appendChild(fig);
    }
    show("moments");
    log(`stills: ${picks.length} tiles from ${sheets.size} sheets`);
  } catch (e) {
    log(`stills: ${e.code || e}`);
  }
}

function load(url) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = url;
  });
}

function progress(s) {
  show("download");
  const frac = s.bytes_total ? s.bytes_done / s.bytes_total : 0;
  $("bar").value = s.state === "ready" ? 1 : frac;
  const eta = s.eta_ms == null ? "" : `, about ${clock(s.eta_ms)} left`;
  $("dl-text").textContent = `${s.state}${s.phase ? ` (${s.phase})` : ""}: ${mb(s.bytes_done)} of ${mb(s.bytes_total)}, ${(s.speed_bps / 1e6).toFixed(1)} MB/s${eta}`;
}

async function followAndStore(jobId) {
  show("cancel");
  running = jobId;
  const final = await helper.follow(jobId, progress);
  show("cancel", false);
  if (final.state === "failed") throw new HelperError(final.error.code, final.error.message, final.error.action, final.error.detail || {});
  if (final.state === "cancelled") { log("job: cancelled"); return; }
  const file = final.files[0];
  log(`job: ready, ${final.files.length} file(s), ${final.height}p${final.fps} ${final.codec}`);
  $("dl-text").textContent = `Storing ${mb(file.bytes)} in the browser…`;
  const size = await store(helper.url(file.path), file.bytes);
  await helper.received(jobId);
  running = null;
  log(`stored: ${size} bytes; the helper's copy is deleted`);
  const root = await navigator.storage.getDirectory();
  const stored = await (await root.getFileHandle(STORED)).getFile();
  onFile(new File([stored], STORED, { type: "video/mp4" }));
}

function store(url, bytes) {
  return new Promise((resolve, reject) => {
    const worker = new Worker("store-worker.js");
    worker.onmessage = (ev) => {
      const m = ev.data;
      if (m.kind === "progress") { $("bar").value = m.done / m.total; }
      if (m.kind === "done") { worker.terminate(); resolve(m.size); }
      if (m.kind === "error") { worker.terminate(); reject(new HelperError("store_failed", m.text, "retry")); }
    };
    worker.postMessage({ url, bytes, name: STORED });
  });
}

/** The stand-in for Offcut's `DropZone` `onFile(file: File)`. */
function onFile(file) {
  $("file-meta").textContent = `onFile: ${file.name}, ${file.size} bytes, ${file.type}`;
  $("file-meta").dataset.size = String(file.size);
  $("player").src = URL.createObjectURL(file);
  show("handed");
  log(`onFile: ${file.size} bytes`);
}

async function go() {
  show("error", false);
  ["details", "captions", "moments", "download", "handed"].forEach((id) => show(id, false));
  if (!helper) { await findHelper(); if (!helper) return; }
  try {
    const root = await navigator.storage.getDirectory();
    await root.removeEntry(STORED).catch(() => {});
    log("probe: asking");
    const probe = await helper.probe($("link").value);
    log(`probe: ${clock(probe.duration_ms)}, ${probe.heights.length} heights`);
    await details(probe);
    const limit = Number($("limit").value) * 60000;
    const from = parseClock($("part-from").value), to = parseClock($("part-to").value);
    const request = { probe_id: probe.probe_id, height: Number($("height").value), accept: ["avc1"], max_duration_ms: limit };
    if (from !== null || to !== null) {
      if (!Number.isFinite(from) || !Number.isFinite(to)) throw new HelperError("bad_part", "Give the part's start and end as h:mm:ss.", "none");
      request.part = { start_ms: from, end_ms: to };
    }
    const job = helper.startJob(request);
    await Promise.all([captions(probe), stills(probe), job.then((j) => followAndStore(j.job_id))]);
  } catch (e) {
    fail(e);
  }
}

$("find").onclick = () => findHelper().catch(fail);
$("launch").onclick = () => startByLink().catch(fail);
$("blocked").onclick = () => card("blocked");
$("go").onclick = () => go();
$("cancel").onclick = async () => {
  if (running && helper) { await helper.cancel(running).catch(fail); log("cancel: asked"); }
};
findHelper().catch(fail);
