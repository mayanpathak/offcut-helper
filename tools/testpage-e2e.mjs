// Drives the test page in the installed Chrome against the real helper and
// checks the whole flow of plan D-25.
//
// Needs playwright-core, which is not a dependency of this project: point
// PLAYWRIGHT_CORE at an installed copy (default: Offcut's). Uses the
// installed Chrome with a throwaway profile.
//
// Run: node tools/testpage-e2e.mjs
//   HELPER=<a debug offcut-helper.exe> (default: the kit's debug build).
//   The helper runs with --fake (contract §11): the fake yt-dlp and the fake
//   YouTube inside it, the scripted FAKE IDs of contract §10. No YouTube call.
// With REAL_LINK=<a YouTube link>, the helper runs for real instead (its
// tools from OFFCUT_HELPER_YTDLP, _DENO, _FFMPEG or the PATH) and one part
// of that video goes through the page. The link is never printed.

import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "..");
const core = process.env.PLAYWRIGHT_CORE
  || path.resolve(repo, "../offcut/node_modules/.pnpm/playwright-core@1.63.0/node_modules/playwright-core");
if (!existsSync(core)) {
  console.error(`playwright-core not found at ${core}; set PLAYWRIGHT_CORE`);
  process.exit(2);
}
const exe = process.env.HELPER
  || "C:/Users/Mayan/offcut-helper-kit/target/debug/offcut-helper.exe";
if (!existsSync(exe)) {
  console.error(`helper not found at ${exe}; build it or set HELPER`);
  process.exit(2);
}
const { chromium } = createRequire(import.meta.url)(core);
const python = process.env.PYTHON || "python";
const PAGE_PORT = 5599;
const realLink = process.env.REAL_LINK;

function start(cmd, args, readyText, keep) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { cwd: repo, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let ready = false;
    const timer = setTimeout(() => reject(new Error(`${cmd} did not start: ${out}`)), 60000);
    const onData = (d) => {
      out += d.toString();
      if (keep) keep.text = out;
      const m = !ready && out.match(readyText);
      if (m) { ready = true; clearTimeout(timer); resolve({ child, match: m }); }
    };
    child.stdout.on("data", onData);
    child.stderr.on("data", onData);
    child.on("exit", (code) => { if (!ready) reject(new Error(`${cmd} exited ${code}: ${out}`)); });
  });
}

const results = [];
async function check(name, fn) {
  const began = Date.now();
  try {
    await fn();
    results.push(`ok    ${name} (${Date.now() - began} ms)`);
  } catch (e) {
    results.push(`FAIL  ${name}: ${String(e.message || e).split("\n")[0]}`);
  }
}
function expect(cond, what) { if (!cond) throw new Error(what); }

const helperOut = { text: "" };
const helperArgs = realLink ? ["--no-tray"] : ["--fake", "--no-tray"];
const helper = await start(exe, helperArgs, /on 127\.0\.0\.1:(\d+)/, helperOut);
const web = await start(python, ["-I", "-u", "-m", "http.server", String(PAGE_PORT), "--bind", "127.0.0.1", "--directory", "testpage"], /Serving HTTP/);
const browser = await chromium.launch({ channel: "chrome", headless: true });
const context = await browser.newContext();
const page = await context.newPage();
const base = `http://localhost:${PAGE_PORT}/`;

async function fresh() {
  await page.goto(base);
  await page.getByTestId("helper-status").filter({ hasText: "Found on port" }).waitFor({ timeout: 10000 });
}
async function ask(link, opts = {}) {
  await page.getByTestId("link").fill(link);
  await page.locator("#limit").fill(opts.limit ?? "150");
  await page.locator("#part-from").fill(opts.from ?? "");
  await page.locator("#part-to").fill(opts.to ?? "");
  if (opts.height) await page.getByTestId("height").selectOption(opts.height);
  await page.getByTestId("go").click();
}
const visible = (id) => page.getByTestId(id).isVisible();
const playable = () => page.locator("#player").evaluate((v) => new Promise((r) => {
  if (v.readyState >= 1) r(v.duration); else { v.onloadedmetadata = () => r(v.duration); v.onerror = () => r(-1); }
}));
async function handedAndPlays([lo, hi], within) {
  await page.getByTestId("handed").waitFor({ timeout: within });
  const size = Number(await page.getByTestId("file-meta").getAttribute("data-size"));
  expect(size > 50000, `size ${size}`);
  const duration = await playable();
  expect(duration >= lo && duration <= hi, `duration ${duration}`);
  const log = await page.getByTestId("log").textContent();
  expect(log.includes("the helper's copy is deleted"), "received not sent");
}

await check("finds the helper on its port", async () => {
  await fresh();
  const text = await page.getByTestId("helper-status").textContent();
  expect(text.includes(`port ${helper.match[1]}`), text);
});

if (realLink) {
  await check("a real link: details, captions and stills, then a 30-second part plays", async () => {
    await fresh();
    await ask(realLink, { height: "720", limit: "150", from: "1:00", to: "1:30" });
    await page.getByTestId("details").waitFor({ timeout: 60000 });
    // Cut on fragment edges (about 5.4 s each): at most one more at each end.
    await handedAndPlays([29.5, 41.5], 300000);
    // Captions and stills load beside the download and may finish after it.
    for (const id of ["captions", "moments"]) {
      const shown = await page.getByTestId(id).waitFor({ timeout: 30000 }).then(() => true, () => false);
      const notes = (await page.getByTestId("log").textContent()).split("\n")
        .filter((l) => /(captions|stills):/.test(l)).join("; ");
      expect(shown, `${id} not shown (${notes})`);
    }
    const tiles = await page.locator("#stills canvas").count();
    expect(tiles > 0, `${tiles} stills`);
  });
}

if (!realLink) {
  await check("a link: details, captions and stills, then the file reaches onFile and plays", async () => {
    await fresh();
    await ask("https://youtu.be/FAKEok00001?t=42", { height: "720" });
    await handedAndPlays([9.5, 10.5], 20000);
    for (const id of ["details", "captions", "moments", "download"]) expect(await visible(id), `${id} not shown`);
    const tiles = await page.locator("#stills canvas").count();
    expect(tiles === 6, `${tiles} stills`);
  });

  for (const [name, link, opts, code] of [
    ["a private video shows its code", "https://www.youtube.com/watch?v=FAKEprivat1", {}, "private"],
    ["text that is not a link is refused", "hello there", {}, "link_not_supported"],
    ["too long without a part asks for a part", "https://youtu.be/FAKEok00001", { limit: "0.1" }, "too_long_pick_part"],
  ]) {
    await check(name, async () => {
      await fresh();
      await ask(link, opts);
      await page.getByTestId("error").waitFor({ timeout: 10000 });
      const got = await page.getByTestId("error").getAttribute("data-code");
      expect(got === code, `code ${got}`);
    });
  }

  await check("a chosen part goes through", async () => {
    await fresh();
    await ask("https://youtu.be/FAKEok00001", { limit: "0.1", from: "0:00", to: "0:05" });
    await handedAndPlays([9.5, 10.5], 20000);
  });

  await check("no captions and no stills: the video still arrives", async () => {
    await fresh();
    await ask("https://www.youtube.com/watch?v=FAKEnocaps1");
    await page.getByTestId("handed").waitFor({ timeout: 20000 });
    expect(!(await visible("captions")) && !(await visible("moments")), "captions or stills shown");
  });

  await check("cancel stops the download", async () => {
    await fresh();
    await ask("https://www.youtube.com/watch?v=FAKEslow001");
    await page.getByTestId("download").waitFor({ timeout: 10000 });
    await page.locator("#cancel").click();
    await page.getByTestId("log").filter({ hasText: "job: cancelled" }).waitFor({ timeout: 10000 });
    expect(!(await visible("handed")), "file handed after cancel");
  });

  await check("a reload during a download picks the job up again", async () => {
    await fresh();
    await ask("https://www.youtube.com/watch?v=FAKEslow001");
    await page.getByTestId("download").waitFor({ timeout: 10000 });
    await page.reload();
    await page.getByTestId("log").filter({ hasText: "reattach: job" }).waitFor({ timeout: 10000 });
    await page.getByTestId("handed").waitFor({ timeout: 120000 });
  });
}

await check("no helper: the install card", async () => {
  helper.child.kill();
  await page.waitForTimeout(500);
  await page.goto(base);
  await page.getByTestId("card").waitFor({ timeout: 15000 });
  const title = await page.locator("#card-title").textContent();
  expect(title === "Install Offcut Helper", title);
});

await check("the user says Windows blocked it: the 'drop the file instead' card (D-19)", async () => {
  await page.getByTestId("blocked").click();
  const title = await page.locator("#card-title").textContent();
  const text = await page.locator("#card-text").textContent();
  expect(title === "Windows blocks this app" && /Drop the video file/.test(text), `${title}: ${text}`);
  expect(await page.locator("#blocked-ask").isHidden(), "the question is gone once answered");
});

await browser.close();
web.child.kill();
helper.child.kill();
for (const r of results) console.log(r);
const failed = results.filter((r) => r.startsWith("FAIL")).length;
console.log(`${results.length - failed} of ${results.length} checks passed`);
if (failed && process.env.SHOW_HELPER_LOG) console.log(helperOut.text.slice(-2000));
process.exit(failed ? 1 : 0);
