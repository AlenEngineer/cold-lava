// Times the app's views on the scale vault in headless Chromium, through harness/server.py.
//
//   PORT=18511 LODE=target/release/lode [REPLAY=answers.json] node tools/scale/views.mjs [OUT] [RUNS]
//
// Each view switch is timed from the key press to the view drawn with no command pending, with
// the longest frame on the way. It runs twice: `harness`, every command answered by the CLI
// (a process and a full scan per call, unlike the app), and `replay`, every command answered at
// from the page itself with the answer recorded in the first pass (a string parsed as Tauri's IPC
// parses it), which leaves the page's own work. The Map's
// per-note `note` calls are answered from OUT/links.json (made by the engine's `scale` example)
// in both passes: through the CLI they would take hours.
import { chromium } from "/home/alen/.cache/mayordomo-shots/node_modules/playwright-core/index.mjs";
import { spawn, spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

if (!process.env.LODE_HARNESS_LOCKED) {
  const lock = `${process.env.HOME}/.cache/lode-harness.lock`;
  const env = { ...process.env, LODE_HARNESS_LOCKED: "1" };
  const run = spawnSync("flock", [lock, process.execPath, ...process.argv.slice(1)], { stdio: "inherit", env });
  process.exit(run.status ?? 1);
}

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = process.argv[2] ?? `${process.env.HOME}/.cache/lode-scale`;
const RUNS = Number(process.argv[3] ?? 3);
const VAULT = `${OUT}/vault`;
const PORT = Number(process.env.PORT ?? 18511);
const ORIGIN = `http://127.0.0.1:${PORT}`;
const SHELL = `${process.env.HOME}/.cache/ms-playwright/chromium_headless_shell-1187/chrome-linux/headless_shell`;
const STUB = readFileSync(`${REPO}harness/stub.js`, "utf8");
const LINKS = JSON.parse(readFileSync(`${OUT}/links.json`, "utf8"));
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const load = () => Number(readFileSync("/proc/loadavg", "utf8").split(" ")[0]);

if (await fetch(`${ORIGIN}/index.html`).then(() => true, () => false)) throw new Error(`port ${PORT} is taken`);
const server = spawn("python3", [`${REPO}harness/server.py`, String(PORT)], { stdio: "inherit", env: process.env });
for (let i = 0; i < 100 && !(await fetch(`${ORIGIN}/index.html`).then(() => true, () => false)); i++) await sleep(100);
const browser = await chromium.launch({ executablePath: SHELL });

/** Counts the commands in flight and the frames, in the page. */
const probe = () => {
  window.__pending = 0;
  const fetch0 = window.fetch.bind(window);
  window.fetch = (...args) => {
    window.__pending += 1;
    return fetch0(...args).finally(() => (window.__pending -= 1));
  };
  window.__frames = [];
  let last = performance.now();
  const frame = (now) => {
    window.__frames.push([now, now - last]);
    last = now;
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  {
    const real = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (cmd, args = {}) => {
      const body = window.__answers?.get(`${cmd} ${JSON.stringify(args)}`);
      if (body === undefined) return real(cmd, args);
      window.__pending += 1;
      try {
        await null;
        const answer = JSON.parse(body);
        if ("err" in answer) throw answer.err;
        return answer.ok;
      } finally {
        window.__pending -= 1;
      }
    };
  }
};

/** Presses `keys`, then waits until every selector of `ready` is on the page with nothing pending: ms, and the longest frame. */
async function timed(page, keys, ready) {
  await page.evaluate(() => (window.__t0 = performance.now()));
  for (const key of keys) await page.keyboard.press(key);
  await page.waitForFunction(
    (ready) => window.__pending === 0 && ready.every((sel) => document.querySelector(sel)) && (window.__done ??= performance.now()) && true,
    ready,
    { timeout: 600000, polling: "raf" },
  );
  return page.evaluate(() => {
    const done = window.__done;
    window.__done = undefined;
    const gaps = window.__frames.filter(([at]) => at >= window.__t0 && at <= done + 20).map(([, gap]) => gap);
    return { ms: done - window.__t0, longest_frame: Math.max(0, ...gaps) };
  });
}

const VIEWS = [
  ["agenda", ["g", "a"], ["#main .agenda"]],
  ["day", ["g", "d"], ["#main .dayview"]],
  ["notes", ["g", "n"], ["#main #nrows"]],
  ["query", ["g", "q"], ["#main .query"]],
  ["history", ["g", "h"], ["#main .history"]],
  ["map", ["g", "m"], ["#main .mapcanvas"]],
];

async function pass(mode, recorded) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  page.on("pageerror", (e) => console.error(`page error: ${e.message}`));
  await page.addInitScript((startup) => (window.__HARNESS = { startup }), VAULT);
  await page.addInitScript(STUB);
  await page.addInitScript(probe);
  await fetch(`${ORIGIN}/harness/reset`, { method: "POST", body: "{}" });
  const answers = new Map();
  await page.route("**/invoke/**", async (route) => {
    const command = new URL(route.request().url()).pathname.split("/").pop();
    const args = route.request().postData() ?? "{}";
    if (command === "note" && mapping) {
      const { path } = JSON.parse(args);
      const note = { path, links: (LINKS[path] ?? []).map((resolved) => ({ resolved })) };
      return route.fulfill({ json: { ok: { note, backlinks: [] } } });
    }
    const key = `${command} ${args}`;
    const response = await route.fetch();
    const body = await response.text();
    answers.set(key, body);
    return route.fulfill({ response, body });
  });
  let mapping = false;
  const result = { load: load() };
  const t = Date.now();
  await page.goto(`${ORIGIN}/index.html`);
  await page.waitForFunction(() => window.__pending === 0 && document.querySelector("#main .agenda"), null, { timeout: 600000, polling: 100 });
  result.open_ms = Date.now() - t;
  if (recorded) await page.evaluate((entries) => (window.__answers = new Map(entries)), [...recorded]);
  const cdp = await context.newCDPSession(page);
  await cdp.send("Profiler.enable");
  const profiled = async (run) => {
    await cdp.send("Profiler.start");
    const out = await run();
    const { profile } = await cdp.send("Profiler.stop");
    const self = new Map();
    const byId = new Map(profile.nodes.map((n) => [n.id, n]));
    profile.samples.forEach((id, i) => {
      const f = byId.get(id).callFrame;
      const name = `${f.functionName || "(anon)"} ${f.url.split("/").pop()}:${f.lineNumber + 1}`;
      self.set(name, (self.get(name) ?? 0) + (profile.timeDeltas[i] ?? 0) / 1000);
    });
    out.top = [...self].filter(([n]) => !n.startsWith("(idle)")).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([n, ms]) => `${n} ${ms.toFixed(0)}ms`);
    return out;
  };
  for (const [name, keys, ready] of VIEWS) {
    const runs = [];
    for (let i = 0; i < RUNS; i++) {
      await timed(page, ["g", "a"], VIEWS[0][2]);
      mapping = name === "map";
      const run = () => timed(page, keys, ready);
      runs.push(await (recorded && i === RUNS - 1 ? profiled(run) : run()));
      mapping = false;
    }
    result[name] = summary(runs);
    if (name === "map" && recorded) result.map_frames = await mapFrames(page);
    console.error(`${mode} ${name}: ${JSON.stringify(result[name])} ${JSON.stringify(result.map_frames ?? "")}`);
  }
  await timed(page, ["g", "a"], VIEWS[0][2]);
  const ticks = [];
  for (let i = 0; i < RUNS; i++) {
    if (!(await page.evaluate(() => document.querySelector("#main .agenda .row.selected")))) await page.keyboard.press("j");
    const before = await page.evaluate(() => document.querySelector("#main .agenda .row.selected")?.dataset.key);
    const run = () => timed(page, ["x"], ["#main .agenda", ".toast"]);
    ticks.push(await (recorded && i === RUNS - 1 ? profiled(run) : run()));
    await timed(page, ["Control+z"], ["#main .agenda"]);
    await page.evaluate(() => document.querySelectorAll(".toast").forEach((t) => t.remove()));
    if (!before) throw new Error("no task picked to tick");
  }
  result.tick = summary(ticks);
  console.error(`${mode} tick: ${JSON.stringify(result.tick)}`);
  result.load_after = load();
  await context.close();
  return { result, answers };
}

/** The Map's frames, as the gaps between animation frames: while its layout settles, then while it is dragged and zoomed. */
async function mapFrames(page) {
  const gaps = async (ms, during = async () => {}) => {
    const t0 = await page.evaluate(() => performance.now());
    await Promise.all([sleep(ms), during()]);
    const list = await page.evaluate((t0) => window.__frames.filter(([at]) => at > t0).map(([, gap]) => gap), t0);
    const s = list.sort((a, b) => a - b);
    const q = (p) => Math.round(s[Math.min(s.length - 1, Math.floor(p * s.length))]);
    return { frames: s.length, p50_ms: q(0.5), p95_ms: q(0.95), max_ms: Math.round(s.at(-1)) };
  };
  const settling = await gaps(3000);
  const box = await page.locator("#main .mapcanvas").boundingBox();
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
  const panning = await gaps(2000, async () => {
    await page.mouse.move(cx, cy);
    await page.mouse.down();
    for (let i = 0; i < 40; i++) await page.mouse.move(cx + 5 * i, cy + 3 * i);
    await page.mouse.up();
    for (let i = 0; i < 20; i++) await page.mouse.wheel(0, i < 10 ? -100 : 100);
  });
  return { settling, panning, subtitle: await page.textContent(".view-head .sub") };
}

function summary(runs) {
  const ms = runs.map((r) => r.ms).sort((a, b) => a - b);
  const frames = runs.map((r) => r.longest_frame).sort((a, b) => a - b);
  const r = (x) => Math.round(x);
  const top = runs.find((r) => r.top)?.top;
  return { median_ms: r(ms[ms.length >> 1]), min_ms: r(ms[0]), max_ms: r(ms.at(-1)), longest_frame_ms: r(frames[frames.length >> 1]), runs: runs.length, ...(top ? { top } : {}) };
}

try {
  // REPLAY=FILE skips the CLI pass and replays the answers an earlier run kept in FILE.
  const kept = process.env.REPLAY;
  const harness = kept ? { result: null, answers: new Map(JSON.parse(readFileSync(kept, "utf8"))) } : await pass("harness", null);
  if (!kept) writeFileSync(`${OUT}/results/answers.json`, JSON.stringify([...harness.answers]));
  const replay = await pass("replay", harness.answers);
  const sizes = Object.fromEntries([...harness.answers].map(([k, v]) => [k.slice(0, 120), v.length]));
  const out = { harness: harness.result, replay: replay.result, answer_bytes: sizes };
  const file = `${OUT}/results/views-${process.env.LABEL ?? "run"}.json`;
  writeFileSync(file, JSON.stringify(out, null, 1));
  console.log(JSON.stringify({ harness: harness.result, replay: replay.result }));
} finally {
  await browser.close();
  server.kill();
}
