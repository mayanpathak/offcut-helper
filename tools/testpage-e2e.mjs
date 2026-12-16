// Drives the test page in the installed Chrome against a helper (by default
// the mock, tools/mock-helper.py) and checks the whole flow of plan D-25.
//
// Needs playwright-core, which is not a dependency of this project: point
// PLAYWRIGHT_CORE at an installed copy (default: Offcut's). Uses the
// installed Chrome with a throwaway profile. No YouTube call is made.
//
// Run: node tools/testpage-e2e.mjs
// With REAL_HELPER=<path to a debug offcut-helper.exe>, the page is checked
// against the real helper instead: it is found, and each call the helper
// does not build yet answers with the contract's own error.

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
const { chromium } = createRequire(import.meta.url)(core);
const python = process.env.PYTHON || "python";
const PAGE_PORT = 5599;

function start(cmd, args, readyText) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { cwd: repo, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const timer = setTimeout(() => reject(new Error(`${cmd} did not start: ${out}`)), 60000);
    const onData = (d) => {
      out += d.toString();
      const m = out.match(readyText);
      if (m) { clearTimeout(timer); resolve({ child, match: m }); }
    };
    child.stdout.on("data", onData);
    child.stderr.on("data", onData);
    child.on("exit", (code) => reject(new Error(`${cmd} exited ${code}: ${out}`)));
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

const real = process.env.REAL_HELPER;
const mock = real
  ? await start(real, [], /on 127\.0\.0\.1:(\d+)/)
  : await start(python, ["-I", "-u", "tools/mock-helper.py"], /mock helper on 127\.0\.0\.1:(\d+)/);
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

await check("finds the helper on its port", async () => {
  await fresh();
  const text = await page.getByTestId("helper-status").textContent();
  expect(text.includes(`port ${mock.match[1]}`), text);
});

if (real) {
  await check("the real helper: a link gets the contract's not_supported until H6", async () => {
    await fresh();
    await ask("https://youtu.be/dQw4w9WgXcQ");
    await page.getByTestId("error").waitFor({ timeout: 10000 });
    const got = await page.getByTestId("error").getAttribute("data-code");
    expect(got === "not_supported", `code ${got}`);
  });
}

if (!real) await check("a link: details, captions and stills, then the file reaches onFile and plays", async () => {
  await fresh();
  await ask("https://youtu.be/dQw4w9WgXcQ?t=42", { height: "720" });
  await page.getByTestId("handed").waitFor({ timeout: 20000 });
  for (const id of ["details", "captions", "moments", "download"]) expect(await visible(id), `${id} not shown`);
  const tiles = await page.locator("#stills canvas").count();
  expect(tiles === 6, `${tiles} stills`);
  const size = Number(await page.getByTestId("file-meta").getAttribute("data-size"));
  expect(size > 100000, `size ${size}`);
  const duration = await page.locator("#player").evaluate((v) => new Promise((r) => {
    if (v.readyState >= 1) r(v.duration); else v.onloadedmetadata = () => r(v.duration);
  }));
  expect(Math.abs(duration - 20) < 0.5, `duration ${duration}`);
  const log = await page.getByTestId("log").textContent();
  expect(log.includes("the helper's copy is deleted"), "received not sent");
});

if (!real) for (const [name, link, opts, code] of [
  ["a private video shows its code", "https://www.youtube.com/watch?v=FAKEprivat1", {}, "private"],
  ["text that is not a link is refused", "hello there", {}, "link_not_supported"],
  ["too long without a part asks for a part", "https://youtu.be/abcdefghijk", { limit: "0.1" }, "too_long_pick_part"],
]) {
  await check(name, async () => {
    await fresh();
    await ask(link, opts);
    await page.getByTestId("error").waitFor({ timeout: 10000 });
    const got = await page.getByTestId("error").getAttribute("data-code");
    expect(got === code, `code ${got}`);
  });
}

if (!real) await check("a chosen part goes through", async () => {
  await fresh();
  await ask("https://youtu.be/abcdefghijk", { limit: "0.1", from: "0:00", to: "0:05" });
  await page.getByTestId("handed").waitFor({ timeout: 20000 });
});

if (!real) await check("no captions and no stills: the video still arrives", async () => {
  await fresh();
  await ask("https://www.youtube.com/watch?v=FAKEnocaps1");
  await page.getByTestId("handed").waitFor({ timeout: 20000 });
  expect(!(await visible("captions")) && !(await visible("moments")), "captions or stills shown");
});

if (!real) await check("cancel stops the download", async () => {
  await fresh();
  await ask("https://www.youtube.com/watch?v=FAKEslow001");
  await page.getByTestId("download").waitFor({ timeout: 10000 });
  await page.locator("#cancel").click();
  await page.getByTestId("log").filter({ hasText: "job: cancelled" }).waitFor({ timeout: 10000 });
  expect(!(await visible("handed")), "file handed after cancel");
});

if (!real) await check("a reload during a download picks the job up again", async () => {
  await page.waitForTimeout(2500);
  await fresh();
  await ask("https://www.youtube.com/watch?v=FAKEslow001");
  await page.getByTestId("download").waitFor({ timeout: 10000 });
  await page.reload();
  await page.getByTestId("log").filter({ hasText: "reattach: job" }).waitFor({ timeout: 10000 });
  await page.getByTestId("handed").waitFor({ timeout: 30000 });
});

await check("no helper: the install card", async () => {
  mock.child.kill();
  await page.waitForTimeout(500);
  await page.goto(base);
  await page.getByTestId("card").waitFor({ timeout: 15000 });
  const title = await page.locator("#card-title").textContent();
  expect(title === "Install Offcut Helper", title);
});

await browser.close();
web.child.kill();
mock.child.kill();
for (const r of results) console.log(r);
const failed = results.filter((r) => r.startsWith("FAIL")).length;
console.log(`${results.length - failed} of ${results.length} checks passed`);
process.exit(failed ? 1 : 0);
