// Test-only: drives crates/app/ui over the real CLI in headless Chromium, checks what it does,
// and screenshots each view and state. node shots.mjs OUT_DIR [SCENARIO]
import { chromium } from "/home/alen/.cache/mayordomo-shots/node_modules/playwright-core/index.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";

// One run at a time on this machine: each holds a headless Chromium of its own, and several at once
// have run the laptop out of memory.
if (!process.env.LODE_HARNESS_LOCKED) {
  const lock = `${process.env.HOME}/.cache/lode-harness.lock`;
  const env = { ...process.env, LODE_HARNESS_LOCKED: "1" };
  const args = [process.execPath, ...process.argv.slice(1)];
  let run = spawnSync("flock", ["-n", "-E", "75", lock, ...args], { stdio: "inherit", env });
  if (run.status === 75) {
    console.error(`Waiting for another harness run to finish (${lock}). Don't wrap this script in flock: it takes the lock itself.`);
    run = spawnSync("flock", [lock, ...args], { stdio: "inherit", env });
  }
  process.exit(run.status ?? 1);
}

const HERE = new URL(".", import.meta.url).pathname;
const OUT = process.argv[2] ?? `${HERE}shots`;
const ONLY = process.argv[3];
const PORT = Number(process.env.PORT ?? 8775);
const ORIGIN = `http://127.0.0.1:${PORT}`;
const EX = `${HERE}ws/example-mine`;
const EMPTY = `${HERE}ws/empty`;
const VAULT = `${HERE}ws/vault`;
const NESTED = `${HERE}ws/nested`;
const SHELL = `${process.env.HOME}/.cache/ms-playwright/chromium_headless_shell-1187/chrome-linux/headless_shell`;
const STUB = readFileSync(`${HERE}stub.js`, "utf8");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

mkdirSync(OUT, { recursive: true });
const fixtures = () => execFileSync("python3", [`${HERE}fixtures.py`]);
fixtures();
if (await fetch(`${ORIGIN}/index.html`).then(() => true, () => false)) {
  console.error(`Another server answers on port ${PORT}, and its answers would be checked instead: set PORT to a free one.`);
  process.exit(1);
}
let finished = false;
const server = spawn("python3", [`${HERE}server.py`, String(PORT)], { stdio: "inherit" });
server.on("exit", (code) => {
  if (finished) return;
  console.error(`The harness server on port ${PORT} stopped (exit ${code}).`);
  process.exit(1);
});
for (let i = 0; i < 100; i++) {
  try {
    await fetch(`${ORIGIN}/index.html`);
    break;
  } catch {
    await sleep(100);
  }
}
if ((await fetch(`${ORIGIN}/harness/pid`).then((r) => r.json()).catch(() => null)) !== server.pid) {
  console.log(`FAIL another server answers on port ${PORT}: run with PORT set to a free one`);
  server.kill();
  process.exit(1);
}

const browser = await chromium.launch({ executablePath: SHELL });
const problems = [];
const calls = async () => (await fetch(`${ORIGIN}/harness/calls`)).json();

/** `clock: false` leaves the page its own time and animation frames, to measure them; `init` runs in the page before the app. */
async function open(theme, { startup = EX, width = 1280, height = 800, clock = true, init = null } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, colorScheme: theme, deviceScaleFactor: 1 });
  const page = await context.newPage();
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") problems.push(`${theme}: console ${m.type()}: ${m.text()}`);
  });
  page.on("pageerror", (e) => problems.push(`${theme}: page error: ${e.message}`));
  await page.addInitScript((startup) => {
    window.__HARNESS = { startup };
  }, startup);
  await page.addInitScript(STUB);
  if (init) await page.addInitScript(init);
  await fetch(`${ORIGIN}/harness/reset`, { method: "POST", body: "{}" });
  if (clock) await page.clock.install({ time: new Date("2026-12-09T10:00:00") });
  await page.goto(`${ORIGIN}/index.html`);
  return page;
}

async function shot(page, name, theme) {
  await sleep(450);
  await page.screenshot({ path: `${OUT}/${name}-${theme}.png` });
}

const keys = async (page, ...list) => {
  for (const key of list) await page.keyboard.press(key);
};
const pickRow = (page, text) =>
  page.evaluate((text) => {
    const row = [...document.querySelectorAll("#main .row, #main tbody tr")].find((r) => r.textContent.includes(text));
    row.click();
  }, text);
const groups = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll(".group")].map((g) => [g.querySelector("h2").textContent, [...g.querySelectorAll(".row .text")].map((t) => t.textContent)]),
  );
const toastTitles = (page) => page.evaluate(() => [...document.querySelectorAll(".toast .t")].map((t) => t.textContent));
const toast = (page, title) => page.waitForFunction((title) => document.querySelector(".toast .t")?.textContent === title, title);
const file = (path) => readFileSync(`${EX}/${path}`, "utf8");
const focused = (page) => page.evaluate(() => document.activeElement.getAttribute("aria-label") ?? document.activeElement.id);
const said = (page, part) => page.textContent(`.when ${part} .said`);
/** The picker's foot, once the engine has answered what saving writes. */
const writes = (page, inside = "") => page.waitForSelector(".when .writes:not([aria-busy])").then(() => page.textContent(`.when .writes${inside}`));
const tokens = (page) =>
  page.waitForSelector(".when .writes:not([aria-busy])").then(() => page.evaluate(() => [...document.querySelectorAll(".when .writes .tok")].map((t) => t.textContent)));
const pressed = (page) => page.evaluate(() => [...document.querySelectorAll('.weekdays [aria-pressed="true"]')].map((b) => b.title));
/** The next ones the picker shows, once they are `want` or the engine's preview has had two seconds. */
async function nextOnes(page, want) {
  const shown = () => [...document.querySelectorAll(".when .next > span")].map((s) => s.textContent);
  const same = (want) => JSON.stringify([...document.querySelectorAll(".when .next > span")].map((s) => s.textContent)) === want;
  await page.waitForFunction(same, JSON.stringify(want), { timeout: 2000 }).catch(() => {});
  return page.evaluate(shown);
}

const JOURNAL = "Journal/2026-12-08.md";
const ASH = "Volcanoes/Eyjafjallajökull.md";
const PLAN = "Journal/2026-12-09.md";

/** The Day view's blocks, in the order j moves through them: their time, words and task, and where they stand. */
const blocks = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll("#main .dayview .block")].map((b) => {
      const { left, top, width, height } = b.getBoundingClientRect();
      return { at: `${b.querySelector(".when .mono").textContent} ${b.querySelector(".text").textContent}`, item: b.dataset.item, left, top, width, height };
    }),
  );
const dayPicked = (page) => page.evaluate(() => document.querySelector("#main .dayview .selected .text")?.textContent);
const dayHead = (page) =>
  page.evaluate(() => [document.querySelector(".view-head h1").textContent, document.querySelector(".view-head .sub").textContent]);
async function openDay(page) {
  await page.waitForSelector(".agenda .row");
  await keys(page, "g", "d");
  await page.waitForSelector(".dayview .block");
}
const DAY_BLOCKS = [
  "08:00 Call the assay office",
  "09:00 Log the weather",
  "10:30–12:00 Sort the sample bags",
  "13:00–14:00 Video call with the assay lab",
  "13:30–14:30 Load the truck",
  "16:00–16:30 Test the camp stove",
  "21:00 Log the weather",
];
const ANYTIME = ["Book the rental truck", "Book the flight", "Email the observatory", "Review the eruption timeline board", "Buy fuel for the camp stove", "Draft the claim application"];
const starts = (seen, wanted) => assert.ok(seen.length === wanted.length && seen.every((s, i) => s.startsWith(wanted[i])), `${JSON.stringify(seen)} doesn't start ${JSON.stringify(wanted)}`);

/** Opens the journal note, which has tasks, links, tags, a table and an image, from the agenda. */
async function openJournal(page) {
  await page.waitForSelector(".agenda .row");
  await pickRow(page, "Finish the");
  await keys(page, "Enter");
  await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "2026-12-08");
  await page.waitForSelector("#note .page li.task");
}
/** Opens the journal note from the Notes view's own list, not from the agenda. */
async function journalInNotes(page) {
  await page.waitForSelector(".agenda .row");
  await keys(page, "g", "n", "/");
  await page.waitForSelector("#search:focus");
  await page.keyboard.type("2026-12-08");
  await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "2026-12-08");
  await page.waitForSelector("#note .page li.task");
}
async function pickTask(page, text) {
  await page.locator("#note .page li.task > .own", { hasText: text }).click();
  assert.match(await selectedTask(page), new RegExp(text));
}
const pageTasks = (page) =>
  page.evaluate(() => [...document.querySelectorAll("#note .page li.task")].map((li) => [li.querySelector(".own").textContent.trim().slice(0, 16), li.classList.contains("done")]));
const selectedTask = (page) => page.textContent("#note .page li.selected > .own");
const SEASON = "Inbox/Field Season.md";
const agendaPicked = (page) => page.textContent(".agenda .row.selected .text");
const focusedRow = (page) => page.evaluate(() => document.activeElement.closest(".row")?.querySelector(".text").textContent ?? document.activeElement.tagName);
/** Waits for the toast that names `task`, which shows once the app is done with the change. */
const told = (page, task) => page.waitForFunction((task) => document.querySelector(".toast.ok .d")?.textContent.includes(task), task);
const toastActs = (page) => page.evaluate(() => [...document.querySelectorAll(".toast .acts .btn")].map((b) => b.textContent));
const checkOf = (page, text) => page.locator("#note .page li.task > .own", { hasText: text }).locator(".check");

const SCENARIOS = {
  async agenda(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const g = await groups(page);
    if (theme === "light") console.log(JSON.stringify(g, null, 1));
    assert.deepEqual(
      g.map(([name]) => name),
      ["Overdue", "Today", "Next 7 days", "Later", "No date"],
    );
    assert.equal(await page.textContent('[data-count="agenda"]'), "16", "4 overdue, 12 planned for today");
    await shot(page, "agenda", theme);
    await page.setViewportSize({ width: 900, height: 800 });
    await shot(page, "agenda-900", theme);
  },

  async notes(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Book the flight");
    await keys(page, "Enter");
    await page.waitForSelector("#note h1");
    assert.equal(await page.textContent("#note h1"), "Field Season");
    assert.match(await page.textContent("#note .back"), /Back to Agenda/);
    assert.match(await selectedTask(page), /Book the flight/, "Enter on a task in the agenda picks it in its note");
    await shot(page, "notes", theme);
    await keys(page, "Enter", "j");
    assert.match(await page.textContent("#note .page li.selected > .own"), /Pack the gas masks/);
    await page.setViewportSize({ width: 900, height: 800 });
    await shot(page, "notes-900", theme);
    await keys(page, "Escape", "Escape");
    await page.waitForSelector(".agenda");
  },

  async search(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "/");
    await page.waitForSelector("#search:focus");
    await page.keyboard.type("krakatoa");
    await page.waitForFunction(() => document.querySelector(".list-meta")?.textContent.includes("line"));
    await page.waitForSelector("#note h1");
    const labels = await page.evaluate(() => [...document.querySelectorAll(".folder-label")].map((l) => l.textContent));
    assert.deepEqual(labels, ["In the text"]);
    assert.equal(await page.textContent(".list-meta > span"), "1 by name · 7 lines in 4 notes");
    await shot(page, "notes-search", theme);
    await page.fill("#search", "zzqx");
    await page.waitForSelector(".notes-list .empty");
    await shot(page, "notes-no-results", theme);
    await keys(page, "Escape");
    await page.waitForFunction(() => document.querySelectorAll("#nrows .nrow").length > 20);
  },

  async query(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    await shot(page, "query", theme);
    await page.setViewportSize({ width: 900, height: 800 });
    await shot(page, "query-900", theme);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.click(".presets button:text-is('Done this week')");
    await page.waitForFunction(() => document.querySelector(".qjson")?.textContent.includes('"done":{"after"'));
    await page.waitForSelector(".results tbody tr");
    const done = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(done.sort(), ["Check Krakatoa numbers", "Draw the cross-section #diagram", "Ring the rental place about the 4x4", "Sketch the Subduction Zone diagram #diagram"]);
    await shot(page, "query-done-week", theme);
    await page.click(".presets button:text-is('Open tasks')");
    await keys(page, "/");
    await page.keyboard.type("zzqx");
    await page.waitForSelector(".table-wrap .empty");
    await shot(page, "query-no-results", theme);
  },

  async keyboard(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "?");
    await page.waitForSelector("#keys:not([hidden])");
    assert.equal(await page.evaluate(() => document.querySelectorAll("#task-keys dt").length), 10);
    await shot(page, "keyboard", theme);
    await keys(page, "Escape");
    assert.equal(await page.isHidden("#keys"), true);
  },

  async firstRun(theme) {
    const page = await open(theme, { startup: null });
    await page.waitForSelector("#firstrun:not([hidden])");
    await shot(page, "first-run", theme);
    await page.fill("#fr-path", "~/No such folder");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.getElementById("fr-err").textContent.includes("no folder"));
    await shot(page, "first-run-error", theme);
    // docs/mine.md's rows that open nothing, each in its own words.
    for (const [folder, says, name] of [
      [VAULT, "is an Obsidian vault", "first-run-vault"],
      [`${HERE}ws/broken`, "/.lode.toml:2 isn't valid TOML", "first-run-broken"],
      [`${HERE}ws/old`, "put back format = 1", "first-run-old"],
      [`${HERE}ws/plain`, "Run lode init on it", "first-run-plain"],
    ]) {
      await page.fill("#fr-path", folder);
      await keys(page, "Enter");
      await page.waitForFunction((says) => document.getElementById("fr-err").textContent.includes(says), says);
      await shot(page, name, theme);
    }
    await page.fill("#fr-path", EMPTY);
    await keys(page, "Enter");
    await page.waitForSelector(".empty h2");
    assert.equal(await page.textContent(".empty h2"), "No notes in this folder yet");
    await shot(page, "empty-workspace", theme);
  },

  async tick(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Ticked");
    assert.match(file("Inbox/Field Season.md"), /- \[x\] Pack the gas masks #trip due:2026-12-12 done:2026-12-09/);
    await shot(page, "ticked", theme);
    await page.waitForFunction(() => ![...document.querySelectorAll(".agenda .row")].some((r) => r.textContent.includes("Pack the gas masks")));
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    await page.waitForFunction(() => [...document.querySelectorAll(".agenda .row")].some((r) => r.textContent.includes("Pack the gas masks")));
    assert.equal(file("Inbox/Field Season.md"), before);

    await pickRow(page, "Pack the gas masks");
    await keys(page, "Enter");
    await page.waitForSelector("#note h1");
    await keys(page, "Enter");
    for (let i = 0; i < 6; i++) {
      if ((await page.textContent("#note .page li.selected > .own")).includes("Pack the gas masks")) break;
      await keys(page, "j");
    }
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector("#note .page li.selected")?.classList.contains("done"));
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Unticked");
    assert.equal(file("Inbox/Field Season.md"), before);
  },

  async recurring(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Review the eruption timeline board");
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent.startsWith("Ticked"));
    assert.deepEqual(await toastTitles(page), ["Ticked · next one scheduled Wed 16 Dec"]);
    assert.match(await page.textContent(".toast .d"), /marked done today · the next one is a new line above it/);
    assert.match(
      file("Journal/2026-11-05.md"),
      /- \[ \] Review the eruption timeline board every:week scheduled:2026-12-16\n- \[x\] Review the eruption timeline board every:week scheduled:2026-12-09 done:2026-12-09\n/,
    );
    await page.waitForFunction(() => document.querySelector("#g-week .row.flash")?.textContent.includes("Review the eruption timeline board"));
    await shot(page, "recurring-tick", theme);
  },

  async escCloses(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".compose"));
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    await page.evaluate(() => document.activeElement.blur());
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".compose"));
    await keys(page, "j");
    await shot(page, "esc-closed", theme);
  },

  async newTask(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.match(await page.textContent(".dest"), /Inbox\.md/);
    assert.match(await page.textContent(".dest"), /new note/);
    await page.keyboard.type("Call the observatory about the permit due:2026-12-10 #trip");
    await shot(page, "new-task", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Added");
    assert.equal(file("Inbox.md"), "- [ ] Call the observatory about the permit due:2026-12-10 #trip\n");
    await page.waitForFunction(() => document.querySelector(".agenda .row.selected")?.textContent.includes("about the permit"));
    await shot(page, "new-task-added", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(existsSync(`${EX}/Inbox.md`), false, "undo takes out the inbox note it made");

    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    await page.keyboard.type("Buy spare filters");
    await keys(page, "ArrowDown");
    await page.waitForSelector("#pick-filter:focus");
    await page.keyboard.type("field doing");
    await page.waitForFunction(() => document.querySelectorAll(".places li").length === 2);
    await shot(page, "new-task-picker", theme);
    await keys(page, "ArrowDown", "Enter");
    await page.waitForSelector("#new-text:focus");
    assert.match(await page.textContent(".dest"), /Field Season › Doing/);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Added");
    assert.match(file("Inbox/Field Season.md"), /## Doing\n\n- \[\/\] Read up on .*\n- \[ \] Buy spare filters\n\n## Done/);

    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".compose"));
    assert.equal(await page.evaluate(() => document.getElementById("app").inert), false);
  },

  async refusedInbox(theme) {
    fixtures();
    // A note a day named by a date lode can't write: `Do` (9th) is no token of lode's.
    writeFileSync(`${EX}/.lode.toml`, 'format = 1\ninbox = "Journal/{date}"\ndate = "Do MMMM YYYY"\n');
    const journal = readdirSync(`${EX}/Journal`);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await toast(page, "Can't follow a setting");
    assert.match(await page.textContent(".toast .d"), /date "Do MMMM YYYY": .*"Do" isn't one/);
    await page.click(".toast.warn .x");
    await page.waitForFunction(() => !document.querySelector(".toast"));
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".dest"), "Inboxrefused", "no note named for an inbox lode won't add to");
    assert.deepEqual(await toastTitles(page), [], "nothing read from a note that isn't there");
    assert.match(await page.textContent(".compose .tip.refused"), /^New tasks in the inbox are refused .*"Do" isn't one\. Pick another place\.$/);
    await page.keyboard.type("Call the observatory about the permit");
    await shot(page, "refused-inbox", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".compose .err")?.textContent.startsWith("Not added"));
    assert.match(await page.textContent(".compose .err"), /"Do" isn't one/);
    await shot(page, "refused-inbox-not-added", theme);
    assert.deepEqual(readdirSync(`${EX}/Journal`), journal, "a refusal writes nothing");
    assert.equal(existsSync(`${EX}/Inbox.md`), false, "nor falls back to Inbox.md");
    await keys(page, "ArrowDown");
    await page.waitForSelector("#pick-filter:focus");
    await page.keyboard.type("field doing");
    await page.waitForFunction(() => document.querySelectorAll(".places li").length === 2);
    await keys(page, "ArrowDown", "Enter");
    await page.waitForSelector("#new-text:focus");
    assert.match(await page.textContent(".dest"), /Field Season › Doing/);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".agenda .row.selected")?.textContent.includes("about the permit"));
    assert.match(file("Inbox/Field Season.md"), /\n- \[ \] Call the observatory about the permit\n/, "another place still takes it");
    assert.deepEqual(await toastTitles(page), ["Added"], "a warning dismissed stays dismissed while lode still refuses");

    // Broken another way with the mine open: the warning says the new why.
    writeFileSync(`${EX}/.lode.toml`, 'format = 1\ninbox = "/Journal/{date}"\n');
    await page.evaluate(() => window.__harnessEmit("workspace-changed", [{ event: "rescanned" }]));
    await page.waitForFunction(() => document.querySelector(".toast.warn .d")?.textContent.includes('it starts with "/"'));
    assert.match(await page.textContent(".toast.warn .d"), /^New tasks .* inbox "\/Journal\/\{date\}\.md" isn't a path in the mine: it starts with "\/"\.$/);
    await shot(page, "refused-inbox-path", theme);

    // Fixed with the mine open: the warning goes, and the inbox is today's note as `date` names it.
    writeFileSync(`${EX}/.lode.toml`, 'format = 1\ninbox = "Journal/{date}"\ndate = "D MMMM YYYY"\n');
    await page.evaluate(() => window.__harnessEmit("workspace-changed", [{ event: "rescanned" }]));
    await page.waitForFunction(() => !document.querySelector(".toast.warn"));
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".dest"), "InboxJournal/9 December 2026.mdnew note");
    assert.equal(await page.textContent(".compose .opts + .tip"), "The inbox is today's daily note, unless you pick another place.");
    await page.keyboard.type("Ask about the permit fee");
    await shot(page, "fixed-inbox", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".agenda .row.selected")?.textContent.includes("permit fee"));
    assert.equal(file("Journal/9 December 2026.md"), "- [ ] Ask about the permit fee\n");
  },

  async dates(theme) {
    fixtures();
    const SEASON = "Inbox/Field Season.md";
    const before = file(SEASON);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.inputValue("#when-day"), "2026-12-12");
    assert.equal(await page.textContent('.when .targets [aria-checked="true"] .day'), "DueSat 12 Dec");
    assert.equal(await page.textContent('.cal-days [aria-selected="true"]'), "12");
    assert.match(await writes(page), /No change yet/);
    await page.keyboard.type("tom");
    assert.equal(await said(page, ".typed"), "Thursday 10 December 2026 · tomorrow");
    assert.equal(await page.textContent('.cal-days [aria-selected="true"]'), "10");
    await keys(page, "Alt+ArrowDown");
    assert.equal(await focused(page), "Thursday 10 December 2026");
    await keys(page, "ArrowDown", "PageDown");
    assert.equal(await page.textContent(".cal-head .t"), "January 2027");
    assert.equal(await focused(page), "Sunday 17 January 2027");
    await keys(page, "PageUp", "ArrowUp");
    assert.equal(await focused(page), "Thursday 10 December 2026");
    assert.equal(await page.inputValue("#when-day"), "2026-12-10");
    await keys(page, "Tab");
    assert.equal(await focused(page), "Time of day");
    await page.keyboard.type("9-10:15");
    assert.equal(await said(page, ".parts"), "From 09:00 to 10:15 · 1 h 15 min");
    await keys(page, "Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "Never");
    await keys(page, "ArrowRight", "ArrowRight", "ArrowRight");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "Weekly");
    await keys(page, "Tab");
    assert.equal(await focused(page), "Every how many");
    await keys(page, "Tab");
    assert.equal(await focused(page), "Thursday");
    await keys(page, "ArrowLeft", "ArrowLeft", "ArrowLeft", "Space");
    assert.deepEqual(await pressed(page), ["Monday", "Thursday"]);
    await keys(page, "Tab", "Tab");
    assert.equal(await focused(page), "Repeats until");
    await page.keyboard.type("2027-01-31");
    assert.equal(await writes(page, " .plain"), "Due Thu 10 Dec · 09:00–10:15 · every week on Monday, Thursday until Sun 31 Jan 2027");
    assert.equal(await page.isVisible(".when .writes .tok"), false, "the fields as written wait folded until asked for");
    assert.deepEqual(await tokens(page), ["time:09:00-10:15", "every:week-on-monday,thursday", "until:2027-01-31", "due:2026-12-10"]);
    const weekly = ["Mon 14 Dec 09:00", "Thu 17 Dec 09:00", "Mon 21 Dec 09:00", "Thu 24 Dec 09:00", "until Sun 31 Jan 2027"];
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    await page.fill("#when-until", "2026-12-20");
    const ending = ["Mon 14 Dec 09:00", "Thu 17 Dec 09:00", "then no more"];
    assert.deepEqual(await nextOnes(page, ending), ending);
    await page.fill("#when-until", "2027-01-31");
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    await shot(page, "dates-picker", theme);
    await page.setViewportSize({ width: 640, height: 720 });
    await shot(page, "dates-picker-640", theme);
    await page.setViewportSize({ width: 1280, height: 800 });
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent.startsWith("Due Thu 10 Dec"));
    assert.equal(await page.textContent(".toast .t"), "Due Thu 10 Dec · 09:00–10:15 · every week on Monday, Thursday until Sun 31 Jan 2027");
    assert.match(
      file(SEASON),
      /\n- \[ \] Pack the gas masks #trip due:2026-12-10 time:09:00-10:15 every:week-on-monday,thursday until:2027-01-31\n/,
      "a field the task has changes where it is, and new ones go at the end of the line",
    );
    await shot(page, "dates-saved", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(SEASON), before, "one undo puts back every field the picker wrote");
  },

  async datesRules(theme) {
    fixtures();
    const ash = file(ASH);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Review the eruption timeline board");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.textContent('.when .targets [aria-checked="true"] .day'), "ScheduledWed 9 Dec");
    assert.equal(await page.textContent('.when .units [aria-checked="true"]'), "Weekly");
    assert.deepEqual(await pressed(page), ["Wednesday"]);
    const weekly = ["Wed 16 Dec", "Wed 23 Dec", "Wed 30 Dec", "Wed 6 Jan 2027"];
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    for (const [unit, rule, next] of [
      ["Daily", "every:day", ["Thu 10 Dec", "Fri 11 Dec", "Sat 12 Dec", "Sun 13 Dec"]],
      ["Weekdays", "every:weekday", ["Thu 10 Dec", "Fri 11 Dec", "Mon 14 Dec", "Tue 15 Dec"]],
      ["Monthly", "every:month", ["Sat 9 Jan 2027", "Tue 9 Feb 2027", "Tue 9 Mar 2027", "Fri 9 Apr 2027"]],
      ["Yearly", "every:year", ["Thu 9 Dec 2027", "Sat 9 Dec 2028", "Sun 9 Dec 2029", "Mon 9 Dec 2030"]],
    ]) {
      await page.click(`.when .units button:text-is("${unit}")`);
      assert.deepEqual(await tokens(page), [rule], unit);
      assert.deepEqual(await nextOnes(page, next), next, unit);
    }
    await page.click('.when .units button:text-is("Monthly")');
    await page.click('.when .months button:text-is("the 2nd Wednesday")');
    assert.deepEqual(await tokens(page), ["every:month-on-the-2nd-wednesday"]);
    const monthly = ["Wed 13 Jan 2027", "Wed 10 Feb 2027", "Wed 10 Mar 2027", "Wed 14 Apr 2027"];
    assert.deepEqual(await nextOnes(page, monthly), monthly);
    await page.click('.when .units button:text-is("Weekly")');
    await page.fill("#when-every", "2");
    assert.deepEqual(await tokens(page), ["every:2-weeks"]);
    const fortnightly = ["Wed 23 Dec", "Wed 6 Jan 2027", "Wed 20 Jan 2027", "Wed 3 Feb 2027"];
    assert.deepEqual(await nextOnes(page, fortnightly), fortnightly);
    for (const [typed, line] of [
      ["22-6", "From 22:00 to 06:00 the next day · 8 h"],
      ["9, 9", "At 09:00"],
      ["9-9", "Not a time: type 9, 9:30, 9-10:15 or 9, 21"],
    ]) {
      await page.fill("#when-time", typed);
      assert.equal(await said(page, ".parts"), line, typed);
    }
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));

    await pickRow(page, "Check the ash advisory");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.$('.when .units [aria-checked="true"]'), null, "a rule the picker can't build picks no unit");
    assert.equal(await page.textContent(".when .raw"), "Repeats “every month on the 1st and 15th”, as written. Pick how it repeats to change it.");
    const twiceMonthly = ["Tue 15 Dec", "Fri 1 Jan 2027", "Fri 15 Jan 2027", "Mon 1 Feb 2027"];
    assert.deepEqual(await nextOnes(page, twiceMonthly), twiceMonthly, "lode follows the rule the picker can't build");
    assert.match(await writes(page), /No change yet/);
    await page.keyboard.type("+3");
    assert.deepEqual(await tokens(page), ["due:2026-12-12"], "a rule kept as written isn't written again");
    await shot(page, "dates-raw-rule", theme);
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
    assert.equal(file(ASH), ash, "Esc writes nothing");
    assert.equal(await page.evaluate(() => document.getElementById("app").inert), false);
  },

  async datesNewTask(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".when-btn"), "No date");
    await page.keyboard.type("Call the observatory about the permit priority:high");
    await keys(page, "ArrowUp");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.textContent(".when .lead"), "“Call the observatory about the permit priority:high”");
    assert.equal(await page.inputValue("#when-day"), "");
    assert.equal(await said(page, ".typed"), "No due date");
    assert.equal(await writes(page), "SavesNothing yet: pick a day, a time or a repeat");
    await page.click(".when .quick button:has-text('This weekend')");
    assert.equal(await said(page, ".typed"), "Saturday 12 December 2026 · in 3 days");
    await page.click(".cal-head button[aria-label='Month after']");
    assert.equal(await page.textContent(".cal-head .t"), "January 2027");
    await page.click(".cal-days button[aria-label='Friday 15 January 2027']");
    assert.equal(await page.inputValue("#when-day"), "2027-01-15");
    assert.equal(await focused(page), "Day", "a click leaves the keys with the field");
    for (const [typed, day] of [
      ["tod", "Wednesday 9 December 2026 · today"],
      ["+3", "Saturday 12 December 2026 · in 3 days"],
      ["+2w", "Wednesday 23 December 2026 · in 14 days"],
      ["+1m", "Saturday 9 January 2027 · in 31 days"],
      ["wknd", "Saturday 12 December 2026 · in 3 days"],
      ["next week", "Monday 14 December 2026 · in 5 days"],
      ["wed", "Wednesday 16 December 2026 · in 7 days"],
      ["2026-12-24", "Thursday 24 December 2026 · in 15 days"],
      ["2026-02-30", "Not a day: type tod, tom, fri, +3 or 2026-12-24"],
      ["fri", "Friday 11 December 2026 · in 2 days"],
    ]) {
      await page.fill("#when-day", typed);
      assert.equal(await said(page, ".typed"), day, typed);
    }
    await keys(page, "Tab");
    assert.equal(await focused(page), "Time of day");
    await page.keyboard.type("9, 21");
    assert.equal(await said(page, ".parts"), "Twice a day: 09:00 and 21:00");
    await keys(page, "Tab", "ArrowRight");
    assert.equal(await page.textContent('.when .units [aria-checked="true"]'), "Daily");
    assert.deepEqual(await tokens(page), ["time:09:00,21:00", "every:day", "due:2026-12-11"]);
    const twice = ["Fri 11 Dec 21:00", "Sat 12 Dec 09:00", "Sat 12 Dec 21:00", "Sun 13 Dec 09:00"];
    assert.deepEqual(await nextOnes(page, twice), twice);
    await shot(page, "dates-new-task", theme);
    await keys(page, "Enter");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".when-btn"), "Due Fri 11 Dec · 09:00, 21:00 · every day");
    await page.click(".when-btn");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.inputValue("#when-day"), "2026-12-11");
    assert.equal(await page.inputValue("#when-time"), "09:00, 21:00");
    await page.fill("#when-time", "");
    await keys(page, "Escape");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".when-btn"), "Due Fri 11 Dec · 09:00, 21:00 · every day", "Esc keeps what was picked before");
    await shot(page, "dates-new-task-compose", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Added");
    assert.equal(
      file("Inbox.md"),
      "- [ ] Call the observatory about the permit priority:high time:09:00,21:00 every:day due:2026-12-11\n",
      "the picked fields go at the end of the line, after one typed in the words",
    );
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(existsSync(`${EX}/Inbox.md`), false, "undo takes out the inbox note it made");
  },

  async datesElsewhere(theme) {
    fixtures();
    const before = file(JOURNAL);
    const page = await open(theme);
    await journalInNotes(page);
    await pickTask(page, "Find a source");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.inputValue("#when-day"), "");
    await page.keyboard.type("tom");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Due Thu 10 Dec");
    assert.match(file(JOURNAL), /\n- \[ \] Find a source for the 1980 death toll #source due:2026-12-10\n/);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);

    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    await pickRow(page, "Renew the travel insurance");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    assert.equal(await page.inputValue("#when-day"), "2026-12-05");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
  },

  async whenRoundTrip(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const lines = [
      "due:2026-12-24",
      "time:09:00-10:15 every:week-on-monday,thursday until:2027-01-31 scheduled:2026-12-10",
      "time:09:00,21:00 every:day-when-done start:2026-12-01 due:2026-12-11",
      "every:2-months-on-the-last-friday due:2026-12-25",
      "every:month-on-the-15th scheduled:2026-12-15",
      "every:month-on-the-2nd-wednesday due:2026-12-09",
      "every:weekday",
      "every:3-years",
    ];
    const back = await page.evaluate(async (lines) => {
      const { whenOf } = await import("./when.js");
      const { create, whenWrites } = await import("./api.js");
      const out = [];
      for (const [i, fields] of lines.entries()) {
        const { item } = await create({ place: null, text: `Round trip ${i} ${fields}` });
        out.push((await whenWrites(null, whenOf(item))).set.join(" "));
      }
      return out;
    }, lines);
    assert.deepEqual(back, lines, "each line's fields as the engine reads them back, written again, are the fields");
  },

  async rewrite(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "r");
    await page.waitForSelector("#rewrite:focus");
    assert.equal(await page.inputValue("#rewrite"), "Pack the gas masks #trip");
    await page.fill("#rewrite", "Pack the gas masks and filters #trip");
    await shot(page, "inline-edit", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Edited");
    assert.match(file("Inbox/Field Season.md"), /- \[ \] Pack the gas masks and filters #trip due:2026-12-12\n/);
    await page.waitForFunction(() => document.querySelector(".agenda .row.selected")?.textContent.includes("and filters"));
    const edited = file("Inbox/Field Season.md");

    await keys(page, "r");
    await page.waitForSelector("#rewrite:focus");
    await page.keyboard.type(" never mind");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.getElementById("rewrite"));
    assert.equal(file("Inbox/Field Season.md"), edited, "Esc writes nothing");

    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), before);

    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "r");
    await page.waitForSelector("#rewrite:focus");
    await shot(page, "inline-edit-query", theme);
    await page.fill("#rewrite", "Pack the gas masks, twice #trip");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Edited");
    assert.match(file("Inbox/Field Season.md"), /- \[ \] Pack the gas masks, twice #trip due:2026-12-12\n/);
  },

  async move(theme) {
    fixtures();
    const [season, journal] = [file("Inbox/Field Season.md"), file("Journal/2026-12-08.md")];
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Draft the VEI comparison table");
    await keys(page, "m");
    await page.waitForSelector("#pick-filter:focus");
    const first = await page.evaluate(() => [...document.querySelectorAll(".places li")].slice(0, 4).map((li) => li.textContent));
    assert.deepEqual(first, ["2026-12-08Journal/", "H1Tuesday 8 December", "H2Tasks", "H2Ideas"], "its own note comes first");
    await shot(page, "move-picker", theme);
    await page.keyboard.type("field to do");
    await page.waitForFunction(() => document.querySelectorAll(".places li").length === 2);
    await keys(page, "ArrowDown", "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Moved");
    assert.match(await page.textContent(".toast .d"), /and the 2 items under it to Field Season › To do/);
    assert.match(
      file("Inbox/Field Season.md"),
      /#trip priority:low due:2027-03-01\n- \[ \] Draft the VEI comparison table for the talk priority:medium due:2026-12-14\n    - \[ \] Pick three eruptions per step\n    - \[x\] Check \[\[Krakatoa\]\] numbers done:2026-12-08\n\n## Doing/,
    );
    assert.doesNotMatch(file("Journal/2026-12-08.md"), /VEI comparison|Pick three|Check \[\[Krakatoa/);
    await page.waitForFunction(() => document.querySelector(".agenda .row.flash")?.textContent.includes("Field Season"));
    await shot(page, "moved", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), season);
    assert.equal(file("Journal/2026-12-08.md"), journal);

    await pickRow(page, "Pack the gas masks");
    await keys(page, "m");
    await page.waitForSelector("#pick-filter:focus");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".picker"));
    assert.equal(file("Inbox/Field Season.md"), season, "closing the picker writes nothing");
  },

  async reorder(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Enter");
    await page.waitForSelector("#note h1");
    await keys(page, "Enter");
    for (let i = 0; i < 6; i++) {
      if ((await page.textContent("#note .page li.selected > .own")).includes("Pack the gas masks")) break;
      await keys(page, "j");
    }
    await keys(page, "Alt+ArrowUp");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Moved up");
    assert.match(file("Inbox/Field Season.md"), /## To do\n\n- \[ \] Pack the gas masks #trip due:2026-12-12\n- \[ \] Book the flight/);
    await page.waitForFunction(() => document.querySelector("#note .page li.task > .own")?.textContent.includes("Pack the gas masks"));
    assert.match(await page.textContent("#note .page li.selected > .own"), /Pack the gas masks/, "the pick stays on the moved task");
    await shot(page, "reordered", theme);
    const moved = file("Inbox/Field Season.md");
    await keys(page, "Alt+ArrowUp");
    await page.waitForFunction(() => document.querySelector("#note .page li.shake"));
    assert.equal(file("Inbox/Field Season.md"), moved, "the first task of its section stays put");
    await keys(page, "Alt+ArrowDown");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Moved down");
    assert.equal(file("Inbox/Field Season.md"), before);
  },

  async cancel(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Delete");
    await toast(page, "Task cancelled");
    assert.match(file("Inbox/Field Season.md"), /- \[-\] Pack the gas masks #trip due:2026-12-12 cancelled:2026-12-09\n/);
    assert.match(await page.textContent(".toast .d"), /stays in Inbox\/Field Season\.md, struck through/);
    await shot(page, "cancel-toast", theme);
    await page.waitForFunction(() => ![...document.querySelectorAll(".agenda .row")].some((r) => r.textContent.includes("Pack the gas masks")));
    await page.click(".toast button:has-text('Undo')");
    await toast(page, "Put back");
    assert.equal(file("Inbox/Field Season.md"), before);
    await page.waitForFunction(() => [...document.querySelectorAll(".agenda .row")].some((r) => r.textContent.includes("Pack the gas masks")));
  },

  async cancelFound(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Delete");
    await toast(page, "Task cancelled");
    await page.click(".toast button:has-text('Show cancelled')");
    await page.waitForFunction(() => document.querySelector(".qjson")?.textContent.includes('"cancelled"'));
    await page.waitForSelector(".results tbody tr");
    const found = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(found.sort(), ["Buy a second tripod", "Pack the gas masks #trip", "Visit a working mine", "Watch the Super Pit's daily blast live"]);
    assert.equal(await page.textContent('.builder .seg button[aria-pressed="true"] >> nth=1'), "Cancelled");
    await shot(page, "cancelled-in-query", theme);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file("Inbox/Field Season.md"), before, "undo works by its key once its notice is gone");
    await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 3);
  },

  async noticesStay(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "x");
    await toast(page, "Ticked");
    await keys(page, "g", "n");
    await page.waitForSelector("#nrows .nrow");
    await page.waitForFunction(() => !document.querySelector(".toast"));
    await shot(page, "notice-gone", theme);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.doesNotMatch(file("Inbox/Field Season.md"), /\[x\] Pack the gas masks/);
  },

  async delete(theme) {
    fixtures();
    const before = file("Journal/2026-12-08.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Draft the VEI comparison table");
    await keys(page, "Shift+Delete");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Deleted");
    assert.match(await page.textContent(".toast .d"), /and the 2 items under it taken out of Journal\/2026-12-08\.md/);
    assert.doesNotMatch(file("Journal/2026-12-08.md"), /VEI comparison|Pick three|Check \[\[Krakatoa/);
    await shot(page, "delete-toast", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Journal/2026-12-08.md"), before);
  },

  async menu(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await page.locator(".agenda .row", { hasText: "Pack the gas masks" }).click({ button: "right" });
    await page.waitForSelector(".menu");
    const labels = await page.evaluate(() => [...document.querySelectorAll(".menu button")].map((b) => b.textContent));
    assert.deepEqual(labels, [
      "Tickx",
      "Edit the wordsr",
      "Dates and repeatd",
      "Move to a note or headingm",
      "Move up in its noteAlt↑",
      "Move down in its noteAlt↓",
      "Cancel taskDel",
      "Delete task and its subtasksShiftDel",
    ]);
    await shot(page, "row-menu", theme);
    await page.click(".menu button:has-text('Cancel')");
    await toast(page, "Task cancelled");
    assert.match(file("Inbox/Field Season.md"), /- \[-\] Pack the gas masks/);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), before);
    await page.locator(".agenda .row", { hasText: "Pack the gas masks" }).click({ button: "right" });
    await page.waitForSelector(".menu");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".menu"));
  },

  async refusedChanged(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const path = `${EX}/Inbox/Field Season.md`;
    writeFileSync(path, file("Inbox/Field Season.md").replace("Pack the gas masks #trip due:2026-12-12", "Pack the gas masks #trip due:2026-12-10"));
    await pickRow(page, "Pack the gas masks");
    await keys(page, "x");
    await page.waitForSelector(".toast.warn");
    assert.deepEqual(await toastTitles(page), ["Not ticked: “Field Season” changed since lode read it"]);
    await page.waitForFunction(() => document.querySelector(".row.flash")?.textContent.includes("Tomorrow"));
    assert.match(file("Inbox/Field Season.md"), /- \[ \] Pack the gas masks #trip due:2026-12-10\n/);
    await shot(page, "refused-changed", theme);

    writeFileSync(path, file("Inbox/Field Season.md").replace("Pack the gas masks #trip", "Pack the gas masks and filters #trip"));
    await keys(page, "x");
    await page.waitForFunction(() => [...document.querySelectorAll(".toast.warn .t")].some((t) => t.textContent.includes("isn't in its note any more")));
    await page.waitForFunction(() => [...document.querySelectorAll(".agenda .row")].some((r) => r.textContent.includes("Pack the gas masks and filters")));
  },

  async watch(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const path = `${EX}/Inbox/Loose thought.md`;
    writeFileSync(path, `${file("Inbox/Loose thought.md")}\n- [ ] Call the observatory due:2026-12-09\n`);
    await page.evaluate(() => window.__harnessEmit("workspace-changed", [{ kind: "note-changed" }]));
    await page.waitForFunction(() => document.querySelector("#g-today")?.textContent.includes("Call the observatory"));
    assert.equal(await page.textContent('[data-count="agenda"]'), "17");
  },

  async undoDoing(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Read up on");
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Ticked");
    assert.match(file("Inbox/Field Season.md"), /- \[x\] Read up on .* done:2026-12-09/);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), before);
    await page.waitForFunction(() => document.querySelector(".row.flash")?.textContent.includes("Read up on"));
  },

  async refusedSymbol(theme) {
    fixtures();
    const before = file(ASH);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Add photos of the 2010 ash plume");
    await keys(page, "x");
    await page.waitForSelector(".toast.warn");
    assert.deepEqual(await toastTitles(page), ["Not ticked: lode can't make this change"]);
    assert.match(await page.textContent(".toast.warn .d"), /can't know what \[\?\] means/);
    assert.equal(file(ASH), before, "a refusal writes nothing");
    await shot(page, "refused-symbol", theme);
    await page.click('.toast.warn button:has-text("Open in editor")');
    await sleep(200);
    assert.deepEqual((await calls()).filter(([c]) => c === "open_in_editor").at(-1), ["open_in_editor", { path: ASH }]);
  },

  async closed(theme) {
    fixtures();
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const mine = readFileSync(`${EX}/.lode.toml`, "utf8");
    writeFileSync(`${EX}/.lode.toml`, "format = 2\n");
    const refused = spawnSync(LODE, ["summary", EX], { encoding: "utf8" });
    writeFileSync(`${EX}/.lode.toml`, mine);
    assert.equal(refused.status, 1, "a mine whose .lode.toml says format = 2 opens nothing");
    const why = refused.stderr.trim().replace(/^lode: /, "");
    // The app drops the mine before it says so, so a change still being read as it closes fails:
    // that says nothing over the first-run screen.
    await fetch(`${ORIGIN}/harness/reset`, { method: "POST", body: "{}" });
    await page.evaluate((why) => {
      window.__harnessEmit("workspace-changed", []);
      window.__harnessEmit("workspace-closed", why);
    }, why);
    await page.waitForSelector("#firstrun:not([hidden])");
    await sleep(300);
    assert.deepEqual(await toastTitles(page), [], "no toast over the closed mine's words");
    assert.equal(await page.inputValue("#fr-path"), EX, "the folder is there to open again once it's fixed");
    assert.equal(await page.textContent("#fr-err"), why);
    assert.equal(await page.isHidden("#app"), true, "nothing of the closed mine stays on screen");
    assert.equal(await page.isHidden("#fr-cancel"), true, "no way back into a closed mine");
    await shot(page, "closed", theme);
  },

  async leftOut(theme) {
    const page = await open(theme, { startup: NESTED });
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "n");
    await page.waitForSelector(".nrow");
    const sub = "2 notes in 1 folder · Their notes, Their vault have their own .lode.toml or .obsidian/, so they're left out";
    assert.equal(await page.textContent(".view-head .sub"), sub);
    await shot(page, "left-out", theme);
  },

  async refusedField(theme) {
    fixtures();
    writeFileSync(`${EX}/${SEASON}`, file(SEASON).replace("#trip due:2026-12-12", "#trip every:fortnightly due:2026-12-12"));
    writeFileSync(`${EX}/${PLAN}`, file(PLAN).replace("time:16:00-16:30 scheduled:2026-12-09", "time:16:00-16:30 scheduled:2026-12-09 priority:urgent"));
    const before = file(SEASON);
    const why = `lode can't follow the repeat rule "every fortnightly": lode doesn't read "fortnightly" there`;
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const mark = page.locator(".agenda .row", { hasText: "Pack the gas masks" }).locator(".problems");
    assert.equal(await mark.textContent(), `every:fortnightly${why}`, "the task shows the field word lode can't trust, and why");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "x");
    await page.waitForSelector(".toast.warn");
    assert.deepEqual(await toastTitles(page), ["Not ticked: lode can't make this change"]);
    assert.equal(await page.textContent(".toast.warn .d"), `Fix every:fortnightly first, by setting or removing every: ${why}.`);
    assert.equal(file(SEASON), before, "a refusal writes nothing");
    await mark.evaluate((m) => m.scrollIntoView({ block: "center" }));
    await shot(page, "refused-field", theme);
    await page.click(".toast.warn .x");

    await keys(page, "g", "q");
    await page.click(".presets button:text-is('Fields to fix')");
    await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 3);
    const found = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(found.sort(), [
      'Find the tide tables [source:: almanac]due:fridaydue is a day, YYYY-MM-DD, and "friday" isn\'t one',
      `Pack the gas masks #tripevery:fortnightly${why}`,
      "Test the camp stovepriority:urgentpriority is highest, high, medium, low or lowest",
    ]);
    await shot(page, "refused-field-query", theme);
    await keys(page, "g", "d");
    await page.waitForSelector(".dayview .block");
    const block = page.locator(".dayview .block", { hasText: "Test the camp stove" });
    assert.equal(await block.locator(".problems").innerText(), "priority:urgent", "a block has room for the word, and its title says why");
    await shot(page, "refused-field-day", theme);

    await keys(page, "g", "a");
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    await page.click('.when .units button:text-is("Weekly")');
    assert.deepEqual(await tokens(page), ["every:week"]);
    await keys(page, "Enter");
    const titled = (start) => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent.startsWith(start));
    await page.waitForFunction(titled, "Due Sat 12 Dec");
    assert.match(file(SEASON), /\n- \[ \] Pack the gas masks #trip every:week due:2026-12-12\n/, "setting the field writes it in place of the word lode couldn't trust");
    await page.waitForFunction(() => {
      const row = [...document.querySelectorAll(".agenda .row")].find((r) => r.textContent.includes("Pack the gas masks"));
      return row && !row.querySelector(".problems");
    });
    await keys(page, "u");
    await page.waitForFunction(titled, "Put back");
    assert.equal(file(SEASON), before, "undo puts the word back");
  },

  async render(theme) {
    fixtures();
    const page = await open(theme, { height: 1000 });
    await openJournal(page);
    assert.deepEqual(await pageTasks(page), [
      ["Finish the Katia", false],
      ["Sketch the Subdu", true],
      ["Draft the VEI co", false],
      ["Pick three erupt", false],
      ["Check Krakatoa n", true],
      ["Find a source fo", false],
    ]);
    assert.equal(await page.locator("#note .page li.task > .own > .check").count(), 6);
    assert.equal(await page.locator("#note .page input").count(), 0);
    assert.equal(await page.locator("#note .page .wide table tbody tr").count(), 3);
    assert.equal(await page.locator('#note .page a[data-path="Volcanoes/Krakatoa.md"]').count(), 2);
    assert.equal(await page.textContent("#note .page a.unresolved"), "Tambora");
    const tags = await page.evaluate(() => [...document.querySelectorAll("#note .page a.tag")].map((a) => a.dataset.tag));
    assert.deepEqual(tags, ["talk", "reading", "diagram", "source"]);
    await page.waitForFunction(() => document.querySelector('#note .page img[data-path="Volcanoes/vei-scale.png"]')?.naturalWidth === 488);
    await shot(page, "render", theme);
    await page.evaluate(() => document.getElementById("note").scrollTo(0, 1e6));
    await shot(page, "render-end", theme);

    await page.click("#note .page a.external");
    await sleep(200);
    assert.deepEqual((await calls()).filter(([c]) => c === "open_url"), [["open_url", { url: "https://www.usgs.gov/programs/VHP" }]]);
    assert.match(page.url(), /index\.html$/);
    await page.click("#note .page a.unresolved");
    await page.click('#note .page a.tag[data-tag="talk"]');
    await page.waitForFunction(() => document.querySelector(".qjson")?.textContent.includes("talk"));
    await keys(page, "g", "n");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "2026-12-08");
    await page.click('#note .page a[data-path="People/Katia and Maurice Krafft.md"]');
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Katia and Maurice Krafft");
  },

  async renderTick(theme) {
    fixtures();
    const before = file(JOURNAL);
    const page = await open(theme);
    await openJournal(page);
    await checkOf(page, "Find a source").click();
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Ticked");
    assert.match(file(JOURNAL), /- \[x\] Find a source for the 1980 death toll #source done:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector("#note .page li.selected")?.classList.contains("done"));
    assert.match(await selectedTask(page), /Find a source/);
    await shot(page, "render-ticked", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);
    await page.waitForFunction(() => !document.querySelector("#note .page li.selected")?.classList.contains("done"));

    await keys(page, "Escape", "Enter");
    assert.match(await selectedTask(page), /Find a source/, "Esc then Enter comes back to the task left");
    await pickTask(page, "Finish the");
    await keys(page, "j", "j", "k");
    assert.match(await selectedTask(page), /Sketch the/);
    await keys(page, "k", "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Ticked");
    assert.match(file(JOURNAL), /- \[x\] Finish the .* done:2026-12-09\n/);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);
  },

  async renderRefused(theme) {
    fixtures();
    const before = file(ASH);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Add photos of the 2010 ash plume");
    await keys(page, "Enter");
    await page.waitForSelector("#note .page li.task");
    await checkOf(page, "Add photos of the 2010 ash plume").click();
    await page.waitForSelector(".toast.warn");
    assert.deepEqual(await toastTitles(page), ["Not ticked: lode can't make this change"]);
    assert.match(await page.textContent(".toast.warn .d"), /can't know what \[\?\] means/);
    assert.equal(file(ASH), before, "a refusal writes nothing");
    await shot(page, "render-refused", theme);
  },

  async renderLive(theme) {
    fixtures();
    const page = await open(theme);
    await openJournal(page);
    writeFileSync(`${EX}/${JOURNAL}`, `${file(JOURNAL)}\nAdded while the note was open, with a [[Lava]] link.\n`);
    await page.evaluate(() => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path: "Journal/2026-12-08.md" }]));
    await page.waitForFunction(() => document.querySelector("#note .page")?.textContent.includes("Added while the note was open"));
    assert.equal(await page.locator('#note .page a[data-path="Concepts/Lava.md"]').count(), 1);
  },

  async ambiguousLinks(theme) {
    fixtures();
    // A second note named Lode: every [[Lode]] in the mine now leads to neither.
    writeFileSync(`${EX}/Mines/Lode.md`, "# Lode\n\nA vein of ore, as the miners say it.\n");
    writeFileSync(
      `${EX}/Inbox/Lode links.md`,
      [
        "# Lode links",
        "",
        "Which [[Lode]] is meant here? Two notes have the name.",
        "",
        "- [[Concepts/Lode]] by its path from the top",
        "- [[./Loose thought|The loose thought]] beside this note",
        "- [Potosí](../Mines/Potos%C3%AD.md) as a Markdown link",
        "- [[#Lode links|This note's heading]]",
        "- [[Tambora]] has no note yet",
        "",
        "%%",
        "- [ ] Ask the assay office which lode they meant",
        "%%",
        "",
      ].join("\n"),
    );
    const could = "“Lode” could be Concepts/Lode.md or Mines/Lode.md";
    try {
      const page = await open(theme, { height: 900 });
      await page.waitForSelector(".agenda .row");
      await keys(page, "g", "n");
      await page.waitForSelector("#nrows .nrow");
      const toFix = () =>
        page.evaluate(() => {
          const rows = [];
          let under = false;
          for (const li of document.querySelectorAll("#nrows > li")) {
            if (li.classList.contains("folder-label")) under = li.textContent === "Links to fix";
            else if (under) rows.push(`${li.querySelector(".title").textContent}: ${li.querySelector(".where").textContent}`);
          }
          return rows;
        });
      const notes = ["Hydrothermal Vent", "Porphyry Copper", "Lode links", "Comstock Lode", "Kalgoorlie", "Potosí", "Prospecting Trip"];
      assert.deepEqual(await toFix(), notes.map((note) => `${note}: ${could}`));

      await page.locator("#nrows .nrow", { hasText: "Lode links" }).first().click();
      await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Lode links");
      const ambiguous = page.locator("#note .page a.ambiguous");
      assert.equal(await ambiguous.textContent(), "Lode");
      assert.equal(await ambiguous.getAttribute("title"), could);
      assert.deepEqual(await pageTasks(page), [["Ask the assay of", false]], "a task between two %% is a task");
      assert.match(await page.textContent("#note .page"), /%%/);
      const either = await page.evaluate(() => [...document.querySelectorAll("#note .links li.ambiguous .either button")].map((b) => b.textContent));
      assert.deepEqual(either, ["Concepts/Lode.md", "Mines/Lode.md"]);
      await shot(page, "links-ambiguous", theme);

      await ambiguous.click();
      await toast(page, could);
      await shot(page, "links-ambiguous-toast", theme);
      await page.click(".toast.warn .x");
      await page.waitForFunction(() => !document.querySelector(".toast.warn"));

      await page.click('#note .links .either button:text-is("Concepts/Lode.md")');
      await page.waitForFunction(() => document.querySelector("#note .path")?.textContent === "Concepts/Lode.md");
      const backlinks = await page.evaluate(() => {
        const sect = [...document.querySelectorAll("#note .side-col .sect")].find((s) => s.querySelector("h3").textContent.startsWith("Backlinks"));
        return [...sect.querySelectorAll(".wikilink")].map((b) => b.textContent);
      });
      assert.deepEqual(backlinks, ["Lode links"], "the link by its path is a backlink; the seven that could mean this note are not");
      const property = (name) =>
        page.evaluate((name) => [...document.querySelectorAll("#note .props tr")].find((tr) => tr.querySelector("th").textContent === name)?.querySelector("td").textContent, name);
      assert.equal(await property("aliases"), "VeinMother Lode", "aliases are a property like any other");
      await shot(page, "links-by-path", theme);

      const VENT = "Concepts/Hydrothermal Vent.md";
      const ventToFix = page.locator("#nrows .nrow", { hasText: could }).filter({ hasText: "Hydrothermal Vent" });
      await ventToFix.click();
      await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Hydrothermal Vent");
      writeFileSync(`${EX}/${VENT}`, file(VENT).replace("[[Lode]]", "[[Concepts/Lode]]"));
      await page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), VENT);
      await ventToFix.waitFor({ state: "detached" });
      assert.deepEqual(await toFix(), notes.filter((note) => note !== "Hydrothermal Vent").map((note) => `${note}: ${could}`));
      assert.equal(await page.textContent("#note h1"), "Hydrothermal Vent", "the page stays on the note whose link was fixed");
      await shot(page, "links-fixed", theme);

      await keys(page, "g", "q");
      await page.waitForSelector(".results tbody tr");
      await keys(page, "/");
      await page.keyboard.type("Write up what we found");
      await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 1);
      await page.click(".results tbody tr .wikilink");
      await toast(page, could);
    } finally {
      fixtures();
    }
  },

  async rawHtml(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "n", "/");
    await page.waitForSelector("#search:focus");
    await page.keyboard.type("pasted");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Pasted page");
    await page.waitForSelector("#note .page details");
    const seen = await page.evaluate(() => {
      const all = [...document.querySelectorAll("#note .page *")];
      return {
        pwned: window.__pwned ?? null,
        tags: [...new Set(all.map((el) => el.tagName.toLowerCase()))].sort(),
        attributes: [...new Set(all.flatMap((el) => [...el.attributes].map((a) => a.name)))].sort(),
        hrefs: [...document.querySelectorAll("#note .page a[href]")].map((a) => a.getAttribute("href")),
        outside: [...document.querySelectorAll("#note .page a[data-href]")].map((a) => a.dataset.href),
      };
    });
    console.log(theme, JSON.stringify(seen));
    assert.equal(seen.pwned, null);
    assert.ok(!seen.tags.some((t) => ["script", "iframe", "style"].includes(t)), seen.tags);
    assert.ok(!seen.attributes.some((a) => a.startsWith("on") || a === "style" || a === "src" || a === "id"), seen.attributes);
    assert.deepEqual(seen.hrefs, []);
    assert.deepEqual(seen.outside, ["https://example.com/vei"]);
    await shot(page, "render-raw-html", theme);
  },

  async seamTick(theme) {
    fixtures();
    const before = file(JOURNAL);
    const page = await open(theme);
    await journalInNotes(page);
    await pickTask(page, "Find a source");
    await keys(page, "x");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Ticked");
    assert.match(file(JOURNAL), /- \[x\] Find a source for the 1980 death toll #source done:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector("#note .page li.selected")?.classList.contains("done"));
    assert.match(await selectedTask(page), /Find a source/);
    await shot(page, "seam-ticked", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);
    await page.waitForFunction(() => document.querySelector("#note .page li.selected:not(.done) > .own")?.textContent.includes("Find a source"));
  },

  async seamCancel(theme) {
    fixtures();
    const before = file(JOURNAL);
    const page = await open(theme);
    await journalInNotes(page);
    await pickTask(page, "Find a source");
    await keys(page, "Delete");
    await toast(page, "Task cancelled");
    assert.match(file(JOURNAL), /- \[-\] Find a source for the 1980 death toll #source cancelled:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector("#note .page li.selected")?.classList.contains("done"));
    await shot(page, "seam-cancelled", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);

    await pickTask(page, "Draft the VEI");
    await keys(page, "Shift+Delete");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Deleted");
    assert.doesNotMatch(file(JOURNAL), /VEI comparison|Pick three|Check \[\[Krakatoa/);
    await page.waitForFunction(() => !document.querySelector("#note .page")?.textContent.includes("Pick three"));
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);
    await page.waitForFunction(() => document.querySelector("#note .page")?.textContent.includes("Pick three"));
  },

  async seamRewrite(theme) {
    fixtures();
    const before = file(JOURNAL);
    const page = await open(theme);
    await journalInNotes(page);
    await pickTask(page, "Find a source");
    await keys(page, "r");
    await shot(page, "seam-rewrite", theme);
    await page.waitForSelector("#rewrite:focus", { timeout: 3000 });
    assert.equal(await page.inputValue("#rewrite"), "Find a source for the 1980 death toll #source");
    await page.fill("#rewrite", "Find two sources for the 1980 death toll #source");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Edited");
    assert.match(file(JOURNAL), /- \[ \] Find two sources for the 1980 death toll #source\n/);
    await page.waitForFunction(() => document.querySelector("#note .page")?.textContent.includes("Find two sources"));
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);
  },

  async seamMove(theme) {
    fixtures();
    const [season, journal] = [file("Inbox/Field Season.md"), file(JOURNAL)];
    const page = await open(theme);
    await journalInNotes(page);
    await pickTask(page, "Draft the VEI");
    await keys(page, "m");
    await page.waitForSelector("#pick-filter:focus");
    await page.keyboard.type("field to do");
    await page.waitForFunction(() => document.querySelectorAll(".places li").length === 2);
    await keys(page, "ArrowDown", "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Moved");
    assert.match(await page.textContent(".toast .d"), /and the 2 items under it to Field Season › To do/);
    assert.match(file("Inbox/Field Season.md"), /#trip priority:low due:2027-03-01\n- \[ \] Draft the VEI comparison table .*\n    - \[ \] Pick three eruptions per step\n    - \[x\] Check \[\[Krakatoa\]\] numbers done:2026-12-08\n\n## Doing/);
    assert.doesNotMatch(file(JOURNAL), /VEI comparison|Pick three|Check \[\[Krakatoa/);
    await page.waitForFunction(() => !document.querySelector("#note .page")?.textContent.includes("Draft the VEI"));
    await shot(page, "seam-moved", theme);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), season);
    assert.equal(file(JOURNAL), journal);
    await page.waitForFunction(() => document.querySelector("#note .page")?.textContent.includes("Draft the VEI"));
  },

  async seamMenu(theme) {
    fixtures();
    const page = await open(theme);
    await journalInNotes(page);
    await page.locator("#note .page li.task > .own", { hasText: "Find a source" }).click({ button: "right" });
    await shot(page, "seam-menu", theme);
    await page.waitForSelector(".menu", { timeout: 3000 });
    const labels = await page.evaluate(() => [...document.querySelectorAll(".menu button")].map((b) => b.textContent));
    assert.equal(labels[0], "Tickx");
    await keys(page, "Escape");
  },

  async narrow(theme) {
    const page = await open(theme, { width: 640, height: 720 });
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "n");
    await page.waitForSelector("#nrows .nrow");
    assert.equal(await page.isVisible("#nrows"), true);
    await shot(page, "notes-640-list", theme);
    await page.click("#nrows .nrow >> nth=3");
    await page.waitForSelector("#notes.has-note #note h1");
    assert.equal(await page.isVisible("#nrows"), false);
    await shot(page, "notes-640-note", theme);
    await keys(page, "Escape");
    assert.equal(await page.isVisible("#nrows"), true);
  },

  async agendaRules(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const texts = (sel) => page.evaluate((sel) => [...document.querySelectorAll(sel)].map((t) => t.textContent), sel);
    const today = await texts("#g-today .row .text");
    assert.ok(today.some((t) => t.startsWith("Draft the claim application")), "planned for today by scheduled:, though due on the 11th");
    assert.match(await page.locator("#g-today .row", { hasText: "Draft the claim application" }).textContent(), /due\s*Fri 11 Dec/);
    assert.match(await page.locator("#g-week .row", { hasText: "Check the weather in Virginia City" }).textContent(), /due\s*Mon 14 Dec.*Sun 13/s);
    const all = await texts(".agenda .row .text");
    assert.ok(!all.some((t) => t.startsWith("Book the motel") || t.startsWith("Walk the old Ophir")), "tasks that start after today wait");
    assert.equal(await page.textContent(".pill.quiet"), "2more not started yet");
    await shot(page, "agenda-rules", theme);
    await page.click(".pill.quiet");
    await page.waitForSelector(".agenda .row.unstarted");
    const waiting = await texts(".agenda .row.unstarted .text");
    starts(waiting.sort(), ["Book the motel in Virginia City", "Walk the old Ophir workings"]);
    assert.match(await page.locator(".row.unstarted", { hasText: "Book the motel" }).textContent(), /Starts Sat 12 Dec/);
    await page.locator("#g-week").scrollIntoViewIfNeeded();
    await shot(page, "agenda-unstarted", theme);
    await page.click(".pill.quiet");
    await page.waitForFunction(() => !document.querySelector(".agenda .row.unstarted"));
  },

  async day(theme) {
    const page = await open(theme);
    await openDay(page);
    assert.deepEqual(await dayHead(page), ["Wednesday 9 December 2026", "Today"]);
    assert.deepEqual(await page.evaluate(() => [...document.querySelectorAll(".view-head .pill")].map((p) => p.textContent)), ["12planned", "0done"]);
    const b = await blocks(page);
    starts(
      b.map((x) => x.at),
      DAY_BLOCKS,
    );
    assert.equal(b[1].item, b[6].item, "a task with two times stands twice");
    assert.equal(b[2].height, 88, "a span is as long as it lasts, a minute to a pixel");
    assert.equal(b[0].height, 28, "a time without an end is a short block");
    assert.ok(b[3].width === b[4].width && b[3].left < b[4].left && b[3].width < b[2].width / 1.8, "overlapping blocks stand side by side");
    const gaps = await page.evaluate(() => [...document.querySelectorAll(".dayview .gap")].map((g) => g.textContent));
    assert.deepEqual(gaps, ["30 min free", "1 h free", "1 h free", "1 h 30 min free", "4 h 30 min free"]);
    starts(await page.evaluate(() => [...document.querySelectorAll(".dayview .anytime .rows:not(.late) .row .text")].map((t) => t.textContent)), ANYTIME);
    const late = await page.evaluate(() => [...document.querySelectorAll(".dayview .anytime .rows.late .row .text")].map((t) => t.textContent));
    starts(late.sort(), ["Learn to tell quartz", "Look up the 2022 eruption", "Read the Royal Society report", "Renew the travel insurance"]);
    const [now, first] = await page.evaluate(() => [".now", ".hours li"].map((s) => document.querySelector(`.dayview ${s}`).getBoundingClientRect().top));
    assert.equal(Math.round(now - first), 4 * 60 - 1, "the now line stands at 10:00");
    await shot(page, "day", theme);
    await page.setViewportSize({ width: 900, height: 800 });
    await shot(page, "day-900", theme);
    await page.setViewportSize({ width: 640, height: 720 });
    await shot(page, "day-640", theme);
  },

  async dayKeys(theme) {
    const page = await open(theme);
    await openDay(page);
    const seen = [await dayPicked(page)];
    for (let i = 0; i < 9; i++) {
      await keys(page, "j");
      seen.push(await dayPicked(page));
    }
    starts(seen, [...DAY_BLOCKS.map((b) => b.replace(/^\S+ /, "")), ...ANYTIME.slice(0, 3)]);
    await keys(page, "k", "k", "k");
    assert.match(await dayPicked(page), /^Log the weather/, "k goes back from the Anytime list to the last block");
    await keys(page, "]");
    await page.waitForFunction(() => document.querySelector(".view-head .sub")?.textContent === "Tomorrow");
    assert.deepEqual(await dayHead(page), ["Thursday 10 December 2026", "Tomorrow"]);
    assert.match(await page.textContent(".dayview .tip"), /Nothing is planned for this day/);
    await shot(page, "day-empty", theme);
    await keys(page, "[", "[");
    await page.waitForFunction(() => document.querySelector(".view-head .sub")?.textContent === "Yesterday");
    assert.deepEqual(await dayHead(page), ["Tuesday 8 December 2026", "Yesterday"]);
    await keys(page, "t");
    await page.waitForFunction(() => document.querySelector(".view-head .sub")?.textContent === "Today");
    await page.waitForSelector(".dayview .block.selected");
    assert.match(await dayPicked(page), /^Call the assay office/);
  },

  async dayMove(theme) {
    fixtures();
    const before = file(PLAN);
    const page = await open(theme);
    await openDay(page);
    await keys(page, "j");
    assert.match(await dayPicked(page), /^Log the weather/);
    await keys(page, "Alt+ArrowDown");
    await toast(page, "Moved to 09:15");
    assert.match(file(PLAN), /- \[ \] Log the weather time:09:15,21:00 every:day scheduled:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector(".dayview .block.selected .when .mono")?.textContent === "09:15");
    await shot(page, "day-moved", theme);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);
    await page.waitForFunction(() => document.querySelector(".dayview .block.selected .when .mono")?.textContent === "09:00");

    await keys(page, "k", "Alt+ArrowUp");
    await toast(page, "Moved to 07:45");
    assert.match(file(PLAN), /- \[ \] Call the assay office about the sample fees time:07:45 scheduled:2026-12-09\n/);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);

    const gone = before.replace(/- \[ \] Call the assay office.*\n/, "");
    writeFileSync(`${EX}/${PLAN}`, gone);
    await keys(page, "Alt+ArrowDown");
    await page.waitForSelector(".toast.warn");
    assert.equal(await page.textContent(".toast.warn .t"), "Not moved: the task isn't in its note any more");
    await page.waitForFunction(() => ![...document.querySelectorAll(".dayview .block")].some((b) => b.textContent.includes("Call the assay office")));
    assert.equal(file(PLAN), gone, "a task deleted on disk is moved nowhere");
    await shot(page, "day-move-gone", theme);
  },

  async dayUntimed(theme) {
    fixtures();
    const before = file(PLAN);
    const page = await open(theme);
    await openDay(page);
    await page.locator(".dayview .anytime .row", { hasText: "Buy fuel for the camp stove" }).click();
    for (const key of ["Alt+ArrowDown", "Alt+ArrowUp"]) {
      await keys(page, key);
      await toast(page, "This task has no time of day");
      assert.equal(file(PLAN), before, `${key} on a task without a time moves nothing in its note`);
    }
    assert.match(await dayPicked(page), /^Buy fuel for the camp stove/);
    await shot(page, "day-untimed", theme);
    await page.click(".toast button:has-text('Set a time')");
    await page.waitForSelector("#when-day:focus");
    await keys(page, "Tab");
    await page.keyboard.type("9");
    assert.equal(await said(page, ".parts"), "At 09:00");
    await keys(page, "Enter");
    await toast(page, "Scheduled Wed 9 Dec · 09:00");
    assert.match(file(PLAN), /- \[ \] Buy fuel for the camp stove scheduled:2026-12-09 time:09:00\n/);
    await page.waitForFunction(() => [...document.querySelectorAll(".dayview .block")].some((b) => b.textContent.includes("Buy fuel")));
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);
  },

  async datesTab(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector("#when-day:focus");
    const means = await page.evaluate(() => [...document.querySelectorAll(".when .targets .means")].map((m) => m.textContent));
    assert.deepEqual(means, ["the day it must be done by", "the day you'll do it, at a time", "hidden until this day"]);
    assert.equal(await page.getAttribute("#when-time", "placeholder"), "9:30 or 9-10:15");
    await page.keyboard.type("tom");
    await keys(page, "Tab");
    await page.keyboard.type("9");
    assert.equal(await page.inputValue("#when-time"), "9", "Tab goes from the day to the time, so the 9 lands there");
    assert.equal(await said(page, ".parts"), "At 09:00");
    await keys(page, "Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "Never");
    await keys(page, "ArrowRight", "ArrowRight", "Tab");
    assert.equal(await focused(page), "when-done");
    await keys(page, "Tab");
    assert.equal(await focused(page), "Repeats until");
    await writes(page);
    await keys(page, "Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "As written in the note");
    await keys(page, "Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "SaveEnter");
    await page.focus("#when-day");
    await keys(page, "Alt+ArrowDown");
    assert.equal(await focused(page), "Thursday 10 December 2026", "the calendar is a key away from the day");
    await keys(page, "ArrowRight");
    assert.equal(await page.inputValue("#when-day"), "2026-12-11");
    await keys(page, "Tab");
    assert.equal(await focused(page), "Time of day");
    await page.click(".as-written summary");
    assert.deepEqual(await tokens(page), ["time:09:00", "every:weekday", "due:2026-12-11"]);
    await shot(page, "dates-tab", theme);
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
  },

  async counts(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    const chips = await page.evaluate(() =>
      Object.fromEntries([...document.querySelectorAll(".view-head .summary .pill")].map((p) => [p.textContent.replace(/^\d+/, ""), Number(p.querySelector("b").textContent)])),
    );
    const groups = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll(".group")].map((g) => [g.id, g.querySelectorAll(".row").length])));
    assert.equal(Object.values(groups).reduce((a, b) => a + b), chips.open, "the groups add up to the open chip");
    assert.equal(chips.overdue, groups["g-overdue"]);
    assert.equal(chips.today, groups["g-today"]);
    assert.equal(chips["in the next 7 days"], groups["g-week"]);
    assert.equal(await page.textContent('[data-count="agenda"]'), String(chips.overdue + chips.today));
    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    const line = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll(".dueline > span")].map((s) => [s.textContent.replace(/^\d+/, ""), Number(s.querySelector("b").textContent)])));
    assert.deepEqual(
      [line.overdue, line.today, line["next 7 days"], line["not started yet"]],
      [chips.overdue, chips.today, chips["in the next 7 days"], chips["more not started yet"]],
      "Query counts the open tasks as the agenda does",
    );
    const matching = Number((await page.textContent(".metrics .big")).match(/^\d+/)[0]);
    assert.equal(Object.values(line).reduce((a, b) => a + b), matching, "the line adds up to what Query found");
    assert.equal(matching, chips.open + chips["more not started yet"]);
    await shot(page, "counts-query", theme);
    await page.click(".presets button:text-is('Overdue')");
    await page.waitForFunction((n) => document.querySelectorAll(".results tbody tr").length === n, chips.overdue);
  },

  async renderChips(theme) {
    fixtures();
    writeFileSync(`${EX}/${PLAN}`, `${file(PLAN)}- [ ] Unread due:friday end due:2026-12-16\n`);
    const before = file(PLAN);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "n", "/");
    await page.waitForSelector("#search:focus");
    await page.keyboard.type("2026-12-09");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "2026-12-09");
    await page.waitForSelector("#note .page li.task .chips");
    const lines = await page.evaluate(() => [...document.querySelectorAll("#note .page li.task > .own")].map((own) => own.textContent));
    const written = /(^|\s)(due|scheduled|start|created|done|cancelled|priority|every|until|time|next):/;
    assert.ok(!lines.some((l) => !l.startsWith("Unread") && written.test(l)), `no field as written:\n${lines.join("\n")}`);
    const line = (words) => lines.find((l) => l.includes(words));
    assert.match(line("Sort the sample bags"), /Sort the sample bags\s*scheduledtoday10:30–12:00$/);
    assert.match(line("Log the weather"), /09:00, 21:00.*every day/);
    assert.match(line("Ring the rental place"), /donetoday|doneWed 9 Dec/);
    assert.match(line("Book the motel"), /dueMon 14 Dec.*startsSat 12 Dec/);
    const ends = await page.evaluate(() => [...document.querySelectorAll("#note .page li.task > .own > .chips")].map((c) => c.previousSibling?.textContent ?? ""));
    assert.ok(!ends.some((t) => /\s$/.test(t)), "no space is left before the chips, which a done task would strike through");
    assert.equal(
      line("Unread"),
      `Unread due:friday enddueWed 16 Decdue:fridaydue is a day, YYYY-MM-DD, and "friday" isn't one`,
      "a field word lode can't read stays as written, with no chip, and is marked with the reason",
    );
    assert.equal(file(PLAN), before, "the note's file keeps its fields");
    await shot(page, "render-chips", theme);
  },

  async dayDrag(theme) {
    fixtures();
    const before = file(PLAN);
    const page = await open(theme);
    await openDay(page);
    const box = await page.locator(".dayview .block", { hasText: "Sort the sample bags" }).boundingBox();
    const [x, y] = [box.x + box.width / 2, box.y + 50];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + 33, { steps: 4 });
    assert.equal(await page.textContent(".dayview .block.dragging .when .mono"), "11:00–12:30", "33 minutes down snaps to 30");
    await page.mouse.move(x, y + 62, { steps: 4 });
    await shot(page, "day-dragging", theme);
    await page.mouse.up();
    await toast(page, "Moved to 11:30–13:00");
    assert.match(file(PLAN), /- \[ \] Sort the sample bags time:11:30-13:00 scheduled:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector(".dayview .block.selected .when .mono")?.textContent === "11:30–13:00");
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);
  },

  async dayTick(theme) {
    fixtures();
    const before = file(PLAN);
    const page = await open(theme);
    await openDay(page);
    await page.locator(".dayview .block", { hasText: "Sort the sample bags" }).click();
    await keys(page, "x");
    await toast(page, "Ticked");
    assert.match(file(PLAN), /- \[x\] Sort the sample bags time:10:30-12:00 scheduled:2026-12-09 done:2026-12-09\n/);
    await page.waitForFunction(() => document.querySelector(".dayview .block.selected")?.classList.contains("done"));
    await page.waitForFunction(() => document.querySelectorAll(".view-head .pill")[1]?.textContent === "1done");
    await shot(page, "day-ticked", theme);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);
    await page.waitForFunction(() => !document.querySelector(".dayview .block.selected")?.classList.contains("done"));
  },

  async undoStack(theme) {
    fixtures();
    const [season, journal] = [file(SEASON), file(JOURNAL)];
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Delete");
    await toast(page, "Task cancelled");
    await page.waitForFunction(() => !document.querySelector(".agenda .row.selected")?.textContent.includes("Pack the gas masks"));
    await keys(page, "u");
    await toast(page, "Put back");
    assert.match(await agendaPicked(page), /Pack the gas masks/, "undo picks the task it put back, not the one that slid into its place");
    assert.equal(await focusedRow(page), await agendaPicked(page), "and the focus is on it");
    await shot(page, "undo-picks-restored", theme);
    await keys(page, "Shift+Delete");
    await toast(page, "Deleted");
    assert.match(await page.textContent(".toast .d"), /Pack the gas masks/);
    assert.equal(file(SEASON), season.replace("- [ ] Pack the gas masks #trip due:2026-12-12\n", ""), "Shift+Del deletes the task put back, and nothing else");

    await pickRow(page, "Finish the");
    await keys(page, "x");
    await told(page, "Finish the");
    assert.notEqual(file(JOURNAL), journal, "x ticks the journal's task");
    await keys(page, "Control+z");
    await toast(page, "Put back");
    assert.equal(file(JOURNAL), journal, "Ctrl+Z undoes the tick");
    assert.deepEqual(await toastActs(page), ["Undou"], "and offers to undo the change before it");
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .d")?.textContent.startsWith("Undid deleting"));
    assert.equal(file(SEASON), season, "a second undo puts the deleted task back");
    await keys(page, "u");
    await toast(page, "Nothing to undo");
    await shot(page, "nothing-to-undo", theme);
    await keys(page, "Control+Shift+z");
    await toast(page, "lode doesn't redo");
  },

  async undoStale(theme) {
    fixtures();
    const journal = file(JOURNAL);
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    for (const [task, path] of [
      ["Read up on", SEASON],
      ["Finish the", JOURNAL],
      ["Renew the travel insurance", SEASON],
    ]) {
      const was = file(path);
      await pickRow(page, task);
      await keys(page, "x");
      await told(page, task);
      assert.notEqual(file(path), was, `x ticks ${task}`);
    }
    writeFileSync(`${EX}/${SEASON}`, `${file(SEASON)}\nWritten in Obsidian.\n`);
    await keys(page, "u");
    await page.waitForSelector(".toast.warn");
    assert.match(await page.textContent(".toast.warn .t"), /^Can't undo ticking “Renew the travel insurance/);
    assert.match(await page.textContent(".toast.warn .d"), /The 1 older change to it can't be undone either\./);
    assert.equal((await toastTitles(page)).length, 1, "the change's own toast no longer offers to undo it");
    assert.match(file(SEASON), /Written in Obsidian/, "the note keeps what the other program wrote");
    await shot(page, "undo-stale", theme);
    await keys(page, "u");
    await told(page, "Undid ticking “Finish the");
    assert.equal(file(JOURNAL), journal, "a change to another note still undoes");
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast.ok .t")?.textContent === "Nothing to undo");
  },

  async focus(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row.selected");
    await keys(page, "j", "j");
    const picked = await agendaPicked(page);
    assert.equal(await focusedRow(page), picked, "j moves the focus with the highlight");
    const check = page.locator(".agenda .row.selected .check");
    assert.equal(await check.getAttribute("aria-label"), picked, "the checkbox is named after its task");
    assert.deepEqual([await check.getAttribute("role"), await check.getAttribute("aria-checked")], ["checkbox", "false"]);
    await keys(page, "?");
    assert.equal(await focused(page), "Close", "the key list takes the focus");
    await shot(page, "keys-focused", theme);
    await keys(page, "Escape");
    assert.equal(await focusedRow(page), picked, "and gives it back to the row");
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    await keys(page, "Escape");
    assert.equal(await focusedRow(page), picked, "a dialog gives it back too");
    await keys(page, "Enter");
    await page.waitForSelector("#note .page li.task.selected");
    assert.ok(await page.evaluate(() => document.activeElement.matches("#note .page li.task.selected")), "in a note, the picked task holds the focus");
    assert.match(await selectedTask(page), new RegExp(picked.slice(0, 12)), "the task Enter was pressed on");
  },

  async backForward(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Field Season");
    assert.match(await selectedTask(page), /Pack the gas masks/, "Enter on a task in the agenda picks it in its note");
    await shot(page, "agenda-enter-picks", theme);
    await keys(page, "Alt+ArrowLeft");
    await page.waitForSelector(".agenda .row.selected");
    assert.match(await agendaPicked(page), /Pack the gas masks/, "back in the agenda, on the task left");

    await keys(page, "/");
    await page.waitForSelector("#search:focus");
    await page.keyboard.type("krakatoa");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Krakatoa");
    await page.click("#note .page a:text-is('Ring of Fire')");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Ring of Fire");
    assert.equal(await page.inputValue("#search"), "", "following the link leaves the search");
    assert.match(await page.textContent("#note .back"), /Back to the search “krakatoa”/);
    await shot(page, "followed-link", theme);
    await keys(page, "Alt+ArrowLeft");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Krakatoa");
    assert.equal(await page.inputValue("#search"), "krakatoa", "a step back brings the search back");
    await keys(page, "Alt+ArrowRight");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Ring of Fire");
    const mouse = (button) => page.evaluate((button) => document.dispatchEvent(new MouseEvent("mouseup", { button, bubbles: true })), button);
    await mouse(3);
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Krakatoa");
    await mouse(4);
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Ring of Fire");
    await page.click("#note .back");
    await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Krakatoa");
  },

  async narrowBack(theme) {
    const page = await open(theme, { width: 640, height: 720 });
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "n");
    await page.waitForSelector("#nrows .nrow");
    await page.click("#nrows .nrow >> nth=3");
    await page.waitForFunction(() => document.querySelector("#notes.has-note #note .back")?.textContent.startsWith("Back to Notes"));
    await shot(page, "notes-640-back", theme);
    await page.click("#note .back");
    await page.waitForFunction(() => !document.querySelector("#notes.has-note"));
    assert.equal(await page.isVisible("#nrows"), true);
    await keys(page, "j", "Enter");
    await page.waitForSelector("#notes.has-note #note .back");
    await keys(page, "Alt+ArrowLeft");
    await page.waitForFunction(() => !document.querySelector("#notes.has-note"));
    await keys(page, "g", "a");
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Enter");
    await page.waitForSelector("#notes.has-note #note .back");
    assert.match(await page.textContent("#note .back"), /Back to Agenda/);
    assert.match(await selectedTask(page), /Pack the gas masks/);
  },

  async history(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "h");
    await page.waitForSelector("#main .year .cell");
    assert.equal(await page.locator("#main .year .cell").count(), 367, "53 weeks, Monday 8 December 2025 to today");
    const today = activityDay("2026-12-09");
    assert.equal(await detail(page), `Today, Wed 9 Dec · ${dayWords(today)} · New: 2026-12-09`);
    await keys(page, "ArrowLeft");
    assert.match(await detail(page), /^Wednesday 2 December 2026 · /);
    await keys(page, "ArrowUp", "ArrowUp");
    assert.match(await detail(page), /^Monday 30 November 2026 · /);
    assert.equal(await page.getAttribute("#main .year .cell.picked", "data-date"), "2026-11-30");
    const august = await page.$$eval('#main .year .cell[data-date^="2026-08-0"], #main .year .cell[data-date^="2026-08-1"]', (cells) => cells.map((c) => c.className));
    assert.ok(august.filter((c) => c.includes("lv0")).length >= 12, "the August fortnight away is blank");
    await page.hover('#main .year .cell[data-date="2026-12-08"]');
    assert.match(await detail(page), /^Tuesday 8 December 2026 · .*New: 2026-12-08/);
    await keys(page, "t");
    assert.match(await detail(page), /^Today/);
    const stats = await page.$$eval("#main .stats .card", (cards) => cards.map((c) => c.textContent));
    assert.equal(stats.length, 5);
    assert.match(stats[4], /^Streak\d+ days?longest \d+$/);
    await shot(page, "history", theme);
    await page.setViewportSize({ width: 640, height: 900 });
    await shot(page, "history-640", theme);
    const wide = await page.$eval("#main .scroll", (el) => el.scrollWidth - el.clientWidth);
    assert.equal(wide, 0, "the calendar fits 640 wide without scrolling sideways");
  },

  async historyQuiet(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "h");
    await page.waitForSelector("#main .qrow");
    const quiet = await page.$$eval('#main [aria-label="Gone quiet"] .qrow', (rows) => rows.map((r) => [r.dataset.path, r.querySelector(".ago").textContent]));
    assert.equal(quiet[0][0], oldest(), "the note left alone longest comes first");
    const months = quiet.map(([, ago]) => ago.match(/(\d+) (month|year)/)).map((m) => (m[2] === "year" ? 12 * m[1] : Number(m[1])));
    assert.deepEqual(months, [...months].sort((a, b) => b - a), "oldest first");
    assert.ok(months.every((m) => m >= 3), "only notes three months quiet or more");
    await page.locator("#main .scroll").evaluate((el) => el.scrollTo(0, el.scrollHeight));
    await shot(page, "history-quiet", theme);
    assert.equal(await page.getAttribute("#main .qrow.selected", "data-path"), quiet[0][0], "the list starts picked on its first note");
    await keys(page, "j", "k");
    assert.equal(await page.getAttribute("#main .qrow.selected", "data-path"), quiet[0][0]);
    await keys(page, "Enter");
    await page.waitForFunction((path) => document.querySelector("#note .path")?.textContent === path, quiet[0][0]);
    assert.match(await page.textContent("#note .back"), /Back to History/);
    for (let i = 0; i < 40 && !(await calls()).some(([cmd]) => cmd === "opened"); i++) await sleep(100);
    const opened = (await calls()).filter(([cmd]) => cmd === "opened");
    assert.deepEqual(opened, [["opened", { path: quiet[0][0] }]], "opening a note logs it once");
    await keys(page, "Escape");
    await page.waitForSelector("#main .qrow.selected");
  },

  async historyEmpty(theme) {
    fixtures();
    const page = await open(theme, { startup: FRESH });
    await page.waitForSelector(".agenda");
    await keys(page, "g", "h");
    await page.waitForSelector("#main .early");
    assert.match(await page.textContent("#main .early b"), /A short history/, "lode's history starts with what it found on opening the folder");
    const lit = await page.$$eval("#main .year .cell:not(.lv0)", (cells) => cells.map((c) => c.dataset.date).sort());
    assert.deepEqual(lit, ["2026-07-02", "2026-08-01", "2026-09-25", "2026-10-29", "2026-10-30", "2026-11-24", "2026-11-30", "2026-12-07"], "each note's file date");
    assert.equal(await page.isVisible("#backfill"), true, "a git repository is offered its history");
    await shot(page, "history-empty", theme);
    await page.setViewportSize({ width: 640, height: 900 });
    await shot(page, "history-empty-640", theme);
    await keys(page, "b");
    await toast(page, "Read the git history");
    await page.waitForFunction(() => !document.querySelector("#main .early"));
    assert.ok((await page.locator("#main .year .cell:not(.lv0)").count()) > 100, "the commits fill the calendar");
    assert.ok((await calls()).some(([cmd]) => cmd === "history_backfill"));
    await page.setViewportSize({ width: 1280, height: 800 });
    await shot(page, "history-backfilled", theme);
  },

  async historyNoRepo(theme) {
    const page = await open(theme, { startup: EX });
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "h");
    await page.waitForSelector("#main .year");
    assert.equal(await page.isVisible("#backfill"), false, "a folder that isn't a git repository has no history to read");
    await keys(page, "b");
    assert.ok(!(await calls()).some(([cmd]) => cmd === "history_backfill"));
  },

  async map(theme) {
    const page = await open(theme);
    await page.waitForSelector(".agenda .row");
    await keys(page, "g", "m");
    await page.waitForSelector("#main .mapcanvas");
    const counts = await page.$$eval("#main .maplegend b", (bs) => bs.map((b) => Number(b.textContent)));
    const listed = await page.evaluate(() => fetch("/invoke/notes", { method: "POST", body: "{}" }).then((r) => r.json()).then((b) => b.ok.length));
    assert.equal(counts.reduce((a, b) => a + b, 0), listed, "the legend counts every note once");
    await sleep(4500);
    await shot(page, "map", theme);
    await keys(page, "ArrowRight");
    const first = await page.textContent("#main .mapstatus b");
    await keys(page, "ArrowLeft");
    assert.ok(await page.textContent("#main .mapstatus b"));
    await keys(page, "+", "+", "+");
    await shot(page, "map-zoomed", theme);
    await keys(page, "0", "Enter");
    await page.waitForSelector("#note h1");
    const opened = await page.textContent("#note h1");
    assert.match(await page.textContent("#note .back"), /Back to Map/);
    await keys(page, "Escape");
    await page.waitForSelector("#main .mapcanvas");
    assert.equal(await page.textContent("#main .mapstatus b"), opened, "back on the map, the note opened is still picked");
    assert.ok(first);
    const point = await dotAt(page);
    assert.ok(point, "pointing at a dot names its note");
    const named = await page.textContent("#main .mapstatus b");
    await page.mouse.click(point.x, point.y);
    await page.waitForFunction((t) => document.querySelector("#note h1")?.textContent === t, named);
    await keys(page, "Escape");
    await page.waitForSelector("#main .mapcanvas");
    await page.setViewportSize({ width: 640, height: 800 });
    await shot(page, "map-640", theme);
  },

  async mapBig(theme) {
    if (theme !== "light") return;
    const links = JSON.parse(readFileSync(`${HERE}ws/big.links.json`, "utf8"));
    const timed = () => {
      window.__frameWork = [];
      const raf = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = (run) =>
        raf((now) => {
          const t = performance.now();
          run(now);
          window.__frameWork.push(performance.now() - t);
        });
    };
    const page = await open(theme, { startup: BIG, clock: false, init: timed });
    await page.waitForSelector(".agenda");
    await keys(page, "g", "m");
    await page.waitForSelector("#main .mapcanvas", { timeout: 240000 });
    const legend = await page.$$eval("#main .maplegend b", (bs) => bs.reduce((n, b) => n + Number(b.textContent), 0));
    assert.equal(legend, 1000);
    const pairs = new Set(Object.entries(links).flatMap(([a, to]) => to.filter((b) => b !== a).map((b) => [a, b].sort().join("\n"))));
    assert.equal(await page.textContent(".view-head .sub"), `1,000 notes, ${pairs.size.toLocaleString("en")} links`, "a line for every pair of notes the fixture links");
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Profiler.enable");
    const work = async (ms, during = async () => {}) => {
      await page.evaluate(() => (window.__frameWork = []));
      await Promise.all([sleep(ms), during()]);
      return page.evaluate(() => window.__frameWork.filter((t) => t > 0.05));
    };
    const stats = (list) => {
      const s = [...list].sort((a, b) => a - b);
      const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))].toFixed(2);
      return `${list.length} frames, p50 ${q(0.5)} ms, p95 ${q(0.95)} ms, max ${s.at(-1).toFixed(2)} ms`;
    };
    const reference = () =>
      page.evaluate(() => {
        const t = performance.now();
        let s = 0;
        for (let i = 0; i < 5e6; i++) s += i * 0.5;
        return performance.now() - t + (s < 0 ? 1 : 0);
      });
    const before = await reference();
    await cdp.send("Profiler.start");
    const settling = await work(2500);
    const { profile } = await cdp.send("Profiler.stop");
    const self = new Map();
    const byId = new Map(profile.nodes.map((n) => [n.id, n]));
    profile.samples.forEach((id, i) => {
      const name = byId.get(id).callFrame.functionName || "(other)";
      self.set(name, (self.get(name) ?? 0) + (profile.timeDeltas[i] ?? 0) / 1000);
    });
    const top = [...self].filter(([name]) => !name.startsWith("(")).sort((a, b) => b[1] - a[1]).slice(0, 5);
    await sleep(4000);
    const box = await page.locator("#main .mapcanvas").boundingBox();
    const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
    const panning = await work(2000, async () => {
      await page.mouse.move(cx, cy);
      await page.mouse.down();
      for (let i = 0; i < 40; i++) await page.mouse.move(cx + 5 * i, cy + 3 * i);
      await page.mouse.up();
      for (let i = 0; i < 20; i++) await page.mouse.wheel(0, i < 10 ? -100 : 100);
    });
    const after = await reference();
    console.log(`  map at 1,000 notes, the app's work in each animation frame:`);
    console.log(`    while the layout settles: ${stats(settling)}; most time in ${top.map(([n, ms]) => `${n} ${ms.toFixed(0)} ms`).join(", ")}`);
    console.log(`    panning and zooming: ${stats(panning)}`);
    console.log(`    reference: 5M additions in the page took ${before.toFixed(0)} ms before and ${after.toFixed(0)} ms after, for how busy the machine was`);
    const p95 = [...panning].sort((a, b) => a - b)[Math.floor(0.95 * panning.length)];
    assert.ok(p95 < 16, `panning 1,000 notes fits a 60 Hz frame (p95 ${p95.toFixed(2)} ms)`);
    await keys(page, "0");
    await sleep(1500);
    await shot(page, "map-big", theme);
    await keys(page, "+", "+", "+", "+");
    await shot(page, "map-big-zoomed", theme);
  },
};

const FRESH = `${HERE}ws/fresh`;
const BIG = `${HERE}ws/big`;
const LODE = process.env.LODE ?? `${HERE}../target/debug/lode`;
/** The example workspace's history, as the engine reads it back. */
const activity = () => JSON.parse(execFileSync(LODE, ["history", EX], { encoding: "utf8" }));
const activityDay = (date) => activity().days.find((d) => d.date === date);
/** What the History view says of a day, as its detail line reads. */
const detail = (page) => page.$$eval("#day-detail > *", (parts) => parts.map((p) => p.textContent).join(" · "));
const dayWords = (d) =>
  [
    [d.changed, "note", "changed"],
    [d.created, "note", "made"],
    [d.tasks_done, "task", "done"],
    [d.tasks_added, "task", "added"],
    [d.opened, "note", "opened"],
  ]
    .filter(([n]) => n)
    .map(([n, one, what]) => `${n} ${n === 1 ? one : `${one}s`} ${what}`)
    .join(", ");
/** The note last changed or opened longest ago. */
const oldest = () => {
  const last = (n) => (n.opened && new Date(n.opened) > new Date(n.changed) ? n.opened : n.changed);
  return activity().notes.sort((a, b) => new Date(last(a)) - new Date(last(b)))[0].path;
};
/** A point on the map over a dot: where the pointer turns to a hand, to click. */
const dotAt = (page) =>
  page.evaluate(() => {
    const canvas = document.querySelector("#main .mapcanvas");
    const box = canvas.getBoundingClientRect();
    for (let y = box.top + 60; y < box.bottom - 60; y += 4)
      for (let x = box.left + 200; x < box.right - 20; x += 4) {
        if (document.elementFromPoint(x, y) !== canvas) continue;
        canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: y, bubbles: true }));
        if (canvas.classList.contains("over")) return { x, y };
      }
    return null;
  });

const unknown = ONLY ? ONLY.split(",").filter((name) => !Object.hasOwn(SCENARIOS, name)) : [];
if (unknown.length) {
  console.log(`FAIL no scenario named ${unknown.map((name) => JSON.stringify(name)).join(", ")}, so none ran`);
  finished = true;
  await browser.close();
  server.kill();
  process.exit(1);
}
/** Memory the harness and everything it started hold now (the server, the browser and its pages), in MB. */
const held = () => {
  const rows = execFileSync("ps", ["-e", "-o", "pid=,ppid=,rss="], { encoding: "utf8" })
    .trim()
    .split("\n")
    .map((line) => line.trim().split(/\s+/).map(Number));
  const tree = new Set([process.pid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [pid, ppid] of rows)
      if (tree.has(ppid) && !tree.has(pid)) {
        tree.add(pid);
        grew = true;
      }
  }
  return { mb: Math.round(rows.filter(([pid]) => tree.has(pid)).reduce((kb, [, , rss]) => kb + rss, 0) / 1024), processes: tree.size };
};
let peak = { mb: 0 };
let failed = false;
for (const [name, run] of Object.entries(SCENARIOS)) {
  if (ONLY && !ONLY.split(",").includes(name)) continue;
  for (const theme of ["light", "dark"]) {
    try {
      await run(theme);
      console.log(`ok   ${name} ${theme}`);
    } catch (error) {
      failed = true;
      console.log(`FAIL ${name} ${theme}: ${error.stack}`);
    } finally {
      const now = held();
      if (now.mb > peak.mb) peak = { ...now, at: `${name} ${theme}` };
      await Promise.all(browser.contexts().map((context) => context.close()));
    }
  }
}
fixtures();
console.log(`peak memory ${peak.mb} MB in ${peak.processes} processes, at the end of ${peak.at}`);
if (problems.length) {
  failed = true;
  console.log(problems.join("\n"));
}
await browser.close();
finished = true;
server.kill();
process.exit(failed ? 1 : 0);
