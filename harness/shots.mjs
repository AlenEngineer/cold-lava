// Test-only: drives crates/app/ui over the real CLI in headless Chromium, checks what it does,
// and screenshots each view and state. node shots.mjs OUT_DIR [SCENARIO]
import { chromium } from "/home/alen/.cache/mayordomo-shots/node_modules/playwright-core/index.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { NONE } from "../crates/app/ui/src/lib/format.js";
import { held } from "./memory.mjs";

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
/** The app's views as `app_settings` gives them, each with its key after `g`. */
const VIEWS = JSON.parse(readFileSync(`${HERE}app-settings.json`, "utf8")).views;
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
  await rolesFit(page, name);
}

/**
 * What on the page breaks ARIA's rule of which role holds which, so that assistive tech can't read
 * a grid as rows of cells or a list as its options (#623). What it skips: anything hidden from
 * assistive tech, and what an option, a cell or a tab holds. An empty listbox is fine.
 */
const misfits = () => {
  const HOLDS = {
    grid: ["row"],
    row: ["gridcell", "columnheader", "rowheader"],
    listbox: ["option"],
    menu: ["menuitem", "menuitemcheckbox", "menuitemradio", "separator"],
    tablist: ["tab"],
  };
  const NATIVE = { A: "link", BUTTON: "button", INPUT: "input", LI: "listitem", SELECT: "combobox", TEXTAREA: "textbox" };
  /** Roles that group or mean nothing: what they hold counts as their parent's. */
  const THROUGH = [null, "group", "rowgroup", "presentation", "none", "generic"];
  const roleOf = (el) => el.getAttribute("role") ?? NATIVE[el.tagName] ?? null;
  const told = (el) => el.checkVisibility() && !el.closest('[aria-hidden="true"]');
  const held = (el) => [...el.children].filter(told).flatMap((kid) => (THROUGH.includes(roleOf(kid)) ? held(kid) : [kid]));
  const named = (el) => `<${el.localName} class="${el.getAttribute("class") ?? ""}"> (${roleOf(el)})`;
  const found = [];
  for (const el of [...document.querySelectorAll("[role]")].filter(told)) {
    const role = roleOf(el);
    if (Object.hasOwn(HOLDS, role)) {
      const kids = held(el);
      for (const kid of kids) if (!HOLDS[role].includes(roleOf(kid))) found.push(`${named(el)} holds ${named(kid)}`);
      if (!kids.length && role !== "listbox") found.push(`${named(el)} holds no ${HOLDS[role][0]}`);
    }
    const holders = Object.keys(HOLDS).filter((holder) => role !== "separator" && HOLDS[holder].includes(role));
    if (!holders.length) continue;
    let up = el.parentElement;
    while (up && THROUGH.includes(roleOf(up))) up = up.parentElement;
    if (!up || !holders.includes(roleOf(up))) found.push(`${named(el)} is in no ${holders.join(" or ")}`);
  }
  return [...new Set(found)];
};
/** Checks the roles of what is on screen: every screenshot and every pill's popover goes through it. */
const rolesFit = async (page, name) => assert.deepEqual(await page.evaluate(misfits), [], `${name}: roles that don't fit together`);

/** The window widths a view is checked at, with their heights: its narrow, middle and full layouts. */
const WIDTHS = [[640, 720], [900, 800], [1280, 800]];
/** Why a person can't read all of `el`, or null when they can: part of it is cut off or spills out. */
const cutOff = (el) => {
  el.scrollIntoView({ block: "nearest", behavior: "instant" });
  const box = el.getBoundingClientRect();
  if (!box.width || !box.height) return "it takes no room";
  const hidden = (e) => {
    const s = getComputedStyle(e);
    return s.overflowX === "hidden" || s.overflowX === "clip" || s.overflowY === "hidden" || s.overflowY === "clip";
  };
  const clips = (e) => {
    if (e.matches("input")) return true;
    const s = getComputedStyle(e);
    return s.overflowX !== "visible" || s.overflowY !== "visible";
  };
  const outside = (inner, room) =>
    inner.left < room.left - 1 || inner.top < room.top - 1 || inner.right > room.right + 1 || inner.bottom > room.bottom + 1;
  for (const e of [el, ...el.querySelectorAll("*")]) {
    if (!(e instanceof HTMLElement)) continue;
    if ((clips(e) || e.clientWidth > 0) && e.scrollWidth > e.clientWidth + 1)
      return `${e.scrollWidth} px of “${e.value || e.textContent}” in ${e.clientWidth} px`;
    if ((clips(e) || e.clientHeight > 0) && e.scrollHeight > e.clientHeight + 1)
      return `${e.scrollHeight} px tall of “${e.value || e.textContent}” in ${e.clientHeight} px`;
    if (e !== el) {
      const cb = e.getBoundingClientRect();
      if (cb.width && cb.height && outside(cb, box))
        return `<${e.localName} class="${e.className}"> spills out of <${el.localName} class="${el.className}">`;
    }
  }
  if (outside(box, { left: 0, top: 0, right: innerWidth, bottom: innerHeight })) return "it runs out of the window";
  for (let up = el.parentElement; up; up = up.parentElement) {
    if (hidden(up) && (up.scrollLeft > 0 || up.scrollTop > 0))
      return `it was clipped inside <${up.localName} class="${up.className}">`;
    if (clips(up) && outside(box, up.getBoundingClientRect()))
      return `it runs out of <${up.localName} class="${up.className}">`;
  }
  return null;
};
/**
 * What a person must see in a view, checked at each of WIDTHS with a screenshot (#558). `must` is
 * the view's own list, kept in its scenario: a line for each thing, in words, and where it is. The
 * marks and echoes beside them give way first. Whatever a change adds that a person must see gets a
 * line. Restores the previous viewport size when done.
 */
async function mustSee(page, name, theme, must) {
  const prev = page.viewportSize();
  const entries = Object.entries(must);
  for (const [width, height] of WIDTHS) {
    await page.setViewportSize({ width, height });
    if (entries.length) await page.locator(entries[0][1]).first().scrollIntoViewIfNeeded();
    await shot(page, `${name}-${width}`, theme);
    for (const [what, where] of entries) assert.equal(await page.locator(where).first().evaluate(cutOff), null, `${name} at ${width}: ${what}`);
  }
  if (prev) await page.setViewportSize(prev);
}

const keys = async (page, ...list) => {
  for (const key of list) await page.keyboard.press(key);
};
/** Waits for the app to open, on Notes with its first row picked. */
const atNotes = (page) => page.waitForSelector("#nrows .nrow.selected");
/** Goes to the agenda once the app is open, and waits for it to be read, with its first task picked. */
async function toAgenda(page) {
  await atNotes(page);
  await keys(page, "g", "a");
  await page.waitForSelector(".agenda .row.selected");
}
const pickRow = (page, text) =>
  page.evaluate((text) => {
    const row = [...document.querySelectorAll("#main .row, #main tbody tr")].find((r) => r.textContent.includes(text));
    row.click();
  }, text);
const groups = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll(".group")].map((g) => [g.querySelector("h2").textContent, [...g.querySelectorAll(".row .text")].map((t) => t.textContent)]),
  );
/** The row menu's entries, each its words then its key. */
const menuLabels = (page) => page.evaluate(() => [...document.querySelectorAll('.menu [role="menuitem"]')].map((b) => [...b.children].map((c) => c.textContent).join("")));
const toastTitles = (page) => page.evaluate(() => [...document.querySelectorAll(".toast .t")].map((t) => t.textContent));
const toast = (page, title) => page.waitForFunction((title) => document.querySelector(".toast .t")?.textContent === title, title);
const file = (path) => readFileSync(`${EX}/${path}`, "utf8");
/** Whether the page asks before it is loaded again or left. */
const holdsReload = (page) => page.evaluate(() => !window.dispatchEvent(new Event("beforeunload", { cancelable: true })));
const focused = (page) => page.evaluate(() => document.activeElement.getAttribute("aria-label") ?? document.activeElement.id);
/**
 * The dates picker (`d` on a task) and the new-task dialog set a task's days, time and repeat with
 * pills, each opening a popover of its own. `scope` is the dialog: ".dialog.when" or ".compose".
 */
const pillAt = (name, scope = ".dialog.when") => `${scope} [data-pill="${name}"] .pill-main`;
const pill = (page, name, scope) => page.locator(pillAt(name, scope));
/** What a pill shows: its value, or its name while unset. */
const pillShows = (page, name, scope) => pill(page, name, scope).textContent().then((t) => t.trim());
/** The popover open: one closing may still be on screen beside it. */
const POP = '.ui-popover[data-state="open"]';
/** Opens a pill's popover with a click. */
async function openPill(page, name, scope) {
  await pill(page, name, scope).click();
  await page.waitForFunction(() => document.querySelector('.ui-popover[data-state="open"]')?.contains(document.activeElement));
  await rolesFit(page, `the ${name} popover`);
}
/** Closes the popover open with Esc, leaving the dialog open. */
async function closePop(page) {
  await keys(page, "Escape");
  await page.waitForFunction(() => !document.querySelector(".ui-popover"));
}
/** What the open popover says of what was typed in it: the day it reads, the times, or why not. */
const said = (page) => page.textContent(`${POP} .read, ${POP} .said, ${POP} .bad`);
/** The picker's foot, once the engine has answered what saving writes. */
const writes = (page, inside = "") => page.waitForSelector(".when .writes:not([aria-busy])").then(() => page.textContent(`.when .writes${inside}`));
const tokens = (page) =>
  page.waitForSelector(".when .writes:not([aria-busy])").then(() => page.evaluate(() => [...document.querySelectorAll(".when .writes .tok")].map((t) => t.textContent)));
/** The weekdays a weekly repeat falls on, as pressed in the Repeat popover. */
const pressed = (page) => page.evaluate(() => [...document.querySelectorAll('.ui-popover[data-state="open"] .days [aria-pressed="true"]')].map((b) => b.getAttribute("aria-label")));
const unitPicked = (page) => page.evaluate(() => document.querySelector('.ui-popover[data-state="open"] .units [aria-pressed="true"]')?.textContent ?? null);
/** The next ones the Repeat popover shows, once they are `want` or the engine's preview has had two seconds. */
async function nextOnes(page, want) {
  const shown = () => [...document.querySelectorAll('.ui-popover[data-state="open"] .next > span:not(.lead)')].map((s) => s.textContent);
  const same = (want) => JSON.stringify([...document.querySelectorAll('.ui-popover[data-state="open"] .next > span:not(.lead)')].map((s) => s.textContent)) === want;
  await page.waitForFunction(same, JSON.stringify(want), { timeout: 2000 }).catch(() => {});
  return page.evaluate(shown);
}
/** Checks the text at `selector` is `want` (null: nothing there), giving the engine two seconds to answer. */
async function shows(page, selector, want, message) {
  const text = (selector) => document.querySelector(selector)?.textContent.trim() ?? null;
  await page.waitForFunction(([selector, want]) => (document.querySelector(selector)?.textContent.trim() ?? null) === want, [selector, want], { timeout: 2000 }).catch(() => {});
  assert.equal(await page.evaluate(text, selector), want, message);
}
/**
 * Holds the app's asks of `cmd` whose arguments `match`, until the function it gives lets them go;
 * with `fail`, answers them at once with that error instead. One on the same `cmd` before it gets the rest.
 */
async function hold(page, cmd, match, fail = null) {
  const url = `**/invoke/${cmd}`;
  let release;
  const gate = new Promise((done) => (release = done));
  const held = [];
  const handler = (route) => {
    if (!match(route.request().postDataJSON())) return route.fallback();
    if (fail) return route.fulfill({ json: { err: fail } });
    held.push(gate.then(() => route.continue()));
  };
  await page.route(url, handler);
  return async () => {
    release();
    await Promise.all(held);
    // Only this hold's: another on the same command stays.
    await page.unroute(url, handler);
  };
}
const isAsk = (cmd, match) => (r) => r.url().endsWith(`/invoke/${cmd}`) && match(r.postDataJSON());
/** Waits for the app's next ask of `cmd` whose arguments `match`. */
const asked = (page, cmd, match) => page.waitForRequest(isAsk(cmd, match));
/** Waits for the engine's answer to it. */
const answered = (page, cmd, match) => page.waitForEvent("requestfinished", isAsk(cmd, match));
/** The app's ask for the note at `path`, for `hold`, `asked` and `answered`. */
const noteAt = (path) => ["note", (a) => a.path === path];
/** Does `during` while the read `start` sets off waits for its ask `held`, then lets that read go on. */
async function whileReading(page, held, start, during) {
  const release = await hold(page, ...held);
  await Promise.all([asked(page, ...held), start()]);
  await during();
  await release();
}
/** The same, with that read waiting for the summary alone: it has the page of the note at `path` already. */
const withPageRead = (page, path, start, during) =>
  whileReading(page, ["summary", () => true], () => Promise.all([answered(page, ...noteAt(path)), answered(page, "render", (a) => a.path === path), start()]), during);
/** Types a day into the open date popover, replacing what was there. */
const typeDay = (page, typed) => page.fill(`${POP} .typed input`, typed);
const typeTime = (page, typed) => page.fill(`${POP} input[aria-label="Time"]`, typed);
/** Types a day into the Repeat popover's until box, then puts it with Enter once the box shows the day it reads. */
const typeUntil = async (page, typed) => {
  await page.fill(`${POP} input[aria-label="Repeats until"]`, typed);
  await page.waitForSelector(`${POP} .row .read`);
  await keys(page, "Enter");
};
/** Whether the dates picker's Save button holds the focus. */
const onSave = (page) => page.evaluate(() => document.activeElement.matches(".dialog.when .foot .btn.primary"));
const saveWhen = (page) => page.click(".dialog.when .foot .btn.primary");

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
  await atNotes(page);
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

/** Types `words` into the place picker just opened, and waits for its answer: a note and the one section they name. */
async function findPlace(page, words) {
  await page.waitForSelector("#pick-filter:focus");
  await page.keyboard.type(words);
  await page.waitForFunction(() => document.querySelectorAll(".places li").length === 2);
}
/** Picks the section `words` name in the place picker just opened. */
async function pickPlace(page, words) {
  await findPlace(page, words);
  await keys(page, "ArrowDown", "Enter");
}
/** The app on a mine whose inbox is a note a day named by a date lode can't write (`Do`, as in 9th, is no token of lode's), once it has said so. */
async function openRefused(theme) {
  fixtures();
  writeFileSync(`${EX}/.lode.toml`, '# by hand\nformat = 1\ninbox = "Journal/{date}"\ndate = "Do MMMM YYYY"\n');
  const page = await open(theme);
  await toAgenda(page);
  await toast(page, "Can't follow a setting");
  return page;
}

/** Opens the journal note, which has tasks, links, tags, a table and an image, from the agenda. */
async function openJournal(page) {
  await toAgenda(page);
  await pickRow(page, "Finish the");
  await keys(page, "Enter");
  await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "2026-12-08");
  await page.waitForSelector("#note .page li.task");
}
/** Opens the journal note from the Notes view's own list, not from the agenda. */
async function journalInNotes(page) {
  await atNotes(page);
  await keys(page, "/");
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
const LOOSE = "Inbox/Loose thought.md";
/** Waits for the note called `title` to be the one in the pane, read or edited. */
const titled = (page, title) => page.waitForFunction((title) => document.querySelector("#note h1")?.textContent === title, title);
/** Opens the note at `path` from the Notes list. */
async function openNote(page, path) {
  await page.locator(`#nrows .nrow[data-path="${path}"]`).first().click();
  await titled(page, path.split("/").at(-1).replace(".md", ""));
}
/** Opens the note at `path` from the Notes list and edits it, with the keys in its text. */
async function editNote(page, path) {
  await openNote(page, path);
  await keys(page, "i");
  await page.waitForSelector("#note-text .cm-content:focus");
}
/** Saves the note being edited, and waits until nothing in it is unsaved. */
async function saveNote(page) {
  await keys(page, "Control+s");
  await page.waitForFunction(() => document.querySelector("#note .unsaved")?.textContent === "");
}
/** The text being edited, as the editor shows it: all of it, or an error when some is too far off to be drawn. */
const textOf = (page) =>
  page.evaluate(() => {
    const text = document.querySelector("#note-text");
    if (text.querySelector(".cm-gap")) throw new Error("the editor hasn't drawn all of its text");
    return [...text.querySelectorAll(".cm-line")].map((line) => line.textContent).join("\n");
  });
/** Waits for the text being edited to be `want`. */
async function holds(page, want) {
  await page
    .waitForFunction(
      (want) => {
        const text = document.querySelector("#note-text");
        if (!text || text.querySelector(".cm-gap")) return false;
        return [...text.querySelectorAll(".cm-line")].map((line) => line.textContent).join("\n") === want;
      },
      want,
    )
    .catch(() => {});
  assert.equal(await textOf(page), want);
}
/** Waits for the marks in the text being edited to be `want`: each a kind and the words marked, a line at a time. */
async function marked(page, want) {
  const read = (want) => {
    const seen = [...document.querySelectorAll("#note-text [class^=cm-lode-]")].map((el) => `${el.className.slice(8)} ${el.textContent}`);
    return want === undefined ? seen : JSON.stringify(seen) === want;
  };
  await page.waitForFunction(read, JSON.stringify(want), { timeout: 5000 }).catch(() => {});
  assert.deepEqual(await page.evaluate(read), want);
}
/** Whether the keys are in the text being edited. */
const inText = (page) => page.evaluate(() => Boolean(document.activeElement.closest("#note-text")));
/** Pastes `text`, and a 1x1 PNG called `png` when given, into the text being edited. */
const pasteIn = (page, { text = "", png = null }) =>
  page.evaluate(
    ({ text, png }) => {
      const bytes = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
      const held = new DataTransfer();
      if (png) held.items.add(new File([Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0))], png, { type: "image/png" }));
      if (text) held.items.add(text, "text/plain");
      document.querySelector("#note-text .cm-content").dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: held }));
    },
    { text, png },
  );
/** Puts `text` in place of all the text being edited, with the keys in it. */
async function typeOver(page, text) {
  await page.focus("#note-text .cm-content");
  await keys(page, "Control+a", "Delete");
  if (text) await pasteIn(page, { text });
}
const agendaPicked = (page) => page.textContent(".agenda .row.selected .text");
const focusedRow = (page) => page.evaluate(() => document.activeElement.closest(".row")?.querySelector(".text").textContent ?? document.activeElement.tagName);
/** Waits for the toast that names `task`, which shows once the app is done with the change. */
const told = (page, task) => page.waitForFunction((task) => document.querySelector(".toast.ok .d")?.textContent.includes(task), task);
const toastActs = (page) => page.evaluate(() => [...document.querySelectorAll(".toast .acts .btn")].map((b) => b.textContent));
/** Waits for `opened` to be called for `path` and returns every `opened` path recorded so far. */
async function openedCalls(path) {
  for (let i = 0; i < 40 && !(await calls()).some(([cmd, a]) => cmd === "opened" && a.path === path); i++) await sleep(100);
  return (await calls()).filter(([cmd]) => cmd === "opened").map(([, a]) => a.path);
}
const checkOf = (page, text) => page.locator("#note .page li.task > .own", { hasText: text }).locator(".check");

const SCENARIOS = {
  async agenda(theme) {
    // A week in the inbox with no date: the Unplanned group. Only here, since the new-task
    // scenarios count on there being no Inbox.md yet.
    const inbox = `${EX}/Inbox.md`;
    writeFileSync(inbox, "- [ ] Sort the field photos created:2026-12-02\n");
    try {
      const page = await open(theme);
      await toAgenda(page);
      const g = await groups(page);
      if (theme === "light") console.log(JSON.stringify(g, null, 1));
      assert.deepEqual(
        g.map(([name]) => name),
        ["Overdue", "Today", "Unplanned", "Next 7 days", "Later", "No date"],
      );
      assert.equal(await page.textContent('[data-count="agenda"]'), "16", "4 overdue, 12 planned for today");
      await shot(page, "agenda", theme);
      await page.click('.pill:has-text("need a date")');
      await page.waitForFunction(() => document.querySelector("#g-unplanned")?.getBoundingClientRect().top < 300);
      assert.equal(await page.textContent("#g-unplanned .row .text"), "Sort the field photos");
      await shot(page, "agenda-unplanned", theme);
      await page.setViewportSize({ width: 900, height: 800 });
      await shot(page, "agenda-900", theme);
    } finally {
      rmSync(inbox);
    }
  },

  async notes(theme) {
    const page = await open(theme);
    await toAgenda(page);
    await pickRow(page, "Book the flight");
    await keys(page, "Enter");
    await titled(page, "Field Season");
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

  async notesEditor(theme) {
    fixtures();
    // The task added from the editor goes to the note being edited, and only the lines edited end anew.
    writeFileSync(`${EX}/.lode.toml`, `format = 1\ninbox = "${LOOSE}"\n`);
    const before = "Olympus Mons?\nMauna Loa\r\nPotosí\n";
    writeFileSync(`${EX}/${LOOSE}`, before);
    const row = (path) => page.locator(`#nrows .nrow[data-path="${path}"]`).first();
    const leaving = '.edit-notice .btn.primary:focus';
    const page = await open(theme);
    try {
      await atNotes(page);
      await editNote(page, LOOSE);
      assert.equal(await holdsReload(page), false, "nothing to lose yet");
      await page.keyboard.type("Ask Ana.\n");
      await mustSee(page, "notes-editor", theme, {
        "the note's text": "#note-text",
        "which note it is": "#note h1",
        "that it isn't saved": '#note .unsaved:text-is("Unsaved")',
        "how to save it": '#note .note-head .btn:has-text("Save")',
        "how to get back to reading": '#note .note-head .btn:has-text("Done")',
        "how to make a note": "#new-note",
      });
      assert.equal(file(LOOSE), before, "nothing is written until it is saved");
      await keys(page, "Control+s");
      await toast(page, "Saved");
      const saved = `Ask Ana.\n${before}`;
      assert.equal(file(LOOSE), saved, "every other line keeps its own ending");
      assert.equal(await page.textContent("#note .unsaved"), "");

      // Only a line of another note holds these words, so the search hides the note being edited.
      await page.fill("#search", "gas masks");
      await page.waitForFunction((path) => {
        const found = [...document.querySelectorAll("#nrows .nrow")];
        return found.length && found.every((row) => row.dataset.path !== path);
      }, LOOSE);
      await page.click('#note .note-head .btn:has-text("Done")');
      await page.waitForFunction(() => document.querySelector("#nrows .nrow.selected") && document.querySelector("#note .page"));
      await titled(page, "Loose thought");
      assert.equal(await page.inputValue("#search"), "", "the search that hid the note is cleared");

      await editNote(page, LOOSE);
      await page.keyboard.type("Tomorrow. ");
      assert.equal(await holdsReload(page), true, "a reload would lose the text");
      await row(SEASON).click();
      await page.waitForSelector(leaving);
      await mustSee(page, "notes-editor-unsaved", theme, {
        "that leaving would lose text": ".edit-notice b",
        "a way to save it": '.edit-notice .btn:has-text("Save")',
        "a way to let it go": '.edit-notice .btn:has-text("Discard")',
        "a way to stay": '.edit-notice .btn:has-text("Keep editing")',
      });
      await keys(page, "Escape");
      await page.waitForSelector("#note-text .cm-content:focus");
      assert.equal(await textOf(page), `Tomorrow. ${saved.replaceAll("\r", "")}`, "Esc keeps the note and its unsaved text");
      await row(SEASON).click();
      await page.click('.edit-notice .btn:has-text("Discard")');
      await titled(page, "Field Season");
      assert.equal(await page.locator("#note-text").count(), 0, "the note gone to is read, not edited");
      assert.equal(file(LOOSE), saved, "discarded text isn't written");

      await editNote(page, LOOSE);
      await page.keyboard.type("Kept. ");
      await row(SEASON).click();
      await page.click(`${leaving}:has-text("Save")`);
      await titled(page, "Field Season");
      assert.equal(file(LOOSE), `Kept. ${saved}`, "Save writes the text, then goes where the person was going");

      // Another note picked while the read a save starts is out, its page of the note left already
      // read, stays picked and is the one edited (#767). The new note's row says that read is drawn.
      const [kept, season] = [file(LOOSE), file(SEASON)];
      await editNote(page, LOOSE);
      await page.keyboard.type("Then. ");
      writeFileSync(`${EX}/Inbox/Arrived.md`, "Hello.\n");
      await withPageRead(page, LOOSE, () => keys(page, "Control+s"), () => openNote(page, SEASON));
      await row("Inbox/Arrived.md").waitFor();
      await titled(page, "Field Season");
      await keys(page, "i");
      await page.waitForSelector("#note-text .cm-content:focus");
      await page.keyboard.type("Here. ");
      await saveNote(page);
      assert.deepEqual([file(LOOSE), file(SEASON)], [`Then. ${kept}`, `Here. ${season}`], "the words go in the note picked last");
      writeFileSync(`${EX}/${LOOSE}`, kept);

      await editNote(page, LOOSE);
      await page.keyboard.type("Now. ");
      await page.click("#new-task");
      await page.waitForSelector("#new-text:focus");
      await page.keyboard.type("Call Ana");
      await keys(page, "Enter");
      await page.waitForSelector(`.compose ${leaving}`);
      await mustSee(page, "new-task-unsaved", theme, {
        "which note's text would be lost": ".compose .edit-notice > span",
        "a way to save it": '.compose .edit-notice .btn:has-text("Save")',
        "a way to let it go": '.compose .edit-notice .btn:has-text("Discard")',
      });
      await keys(page, "Escape");
      await page.waitForSelector(".compose .err");
      assert.equal(await page.inputValue("#new-text"), "Call Ana", "the task's words stay");
      assert.equal(file(LOOSE), `Kept. ${saved}`, "no task is written under unsaved text");
      await keys(page, "Enter");
      await page.click(`.compose ${leaving}`);
      await toast(page, "Added");
      assert.match(file(LOOSE), /^Now\. Kept\. [^]*- \[ \] Call Ana/, "the text is saved, then the task is added to it");
      await page.waitForSelector("#note .page li.task");

      await editNote(page, LOOSE);
      await marked(page, ["marker [ ]"]);
      await page.keyboard.type("Late. ");
      assert.equal(await page.evaluate(() => window.__harnessClose()), false, "the window stays open over unsaved text");
      await page.waitForSelector(leaving);
      await page.click('.edit-notice .btn:has-text("Discard")');
      await page.waitForFunction(() => window.__harnessClosed);

      await editNote(page, LOOSE);
      await page.keyboard.type("Mine. ");
      writeFileSync(`${EX}/${LOOSE}`, "Written in Obsidian.\n");
      await keys(page, "Control+s");
      await page.waitForSelector('.edit-notice:has-text("Another program")');
      await mustSee(page, "notes-editor-conflict", theme, {
        "that another program changed the note": ".edit-notice b",
        "a way to read it again": '.edit-notice .btn:has-text("Reload from disk")',
        "a way to keep the text on screen": '.edit-notice .btn:has-text("Keep editing")',
      });
      assert.equal(file(LOOSE), "Written in Obsidian.\n", "what the other program wrote stays");
      await page.click('.edit-notice .btn:has-text("Reload from disk")');
      await holds(page, "Written in Obsidian.\n");

      // Nothing is unsaved, so what another program writes comes in, around the caret (#740).
      const syncDisk = async (text) => {
        writeFileSync(`${EX}/${LOOSE}`, text);
        await page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), LOOSE);
        await holds(page, text);
      };
      await keys(page, "ArrowRight", "ArrowRight");
      await syncDisk("Synced #trip.\nWritten in Obsidian.\n");
      await marked(page, ["tag #trip"]);
      await page.keyboard.type("[it's] ");
      await holds(page, "Synced #trip.\nWr[it's] itten in Obsidian.\n");
      // Twice proves the synced line is not in undo history.
      await keys(page, "Control+z", "Control+z");
      await holds(page, "Synced #trip.\nWritten in Obsidian.\n");
      assert.equal(await page.textContent("#note .unsaved"), "", "undo takes back what was typed, not what was read");

      // External sync cases (#740): [initial, moveKeys, synced, typed, afterTyped].
      const SYNC_CASES = [
        [
          "# Packing\n- [ ] Tent\n",
          ["Control+Home", "ArrowDown"],
          "# Packing\n- [ ] Torch\n- [ ] Tent\n",
          "!",
          "# Packing\n- [ ] Torch\n!- [ ] Tent\n",
        ],
        [
          "# Packing\n- [ ] Boots\n- [ ] Tent\n",
          ["Control+Home", "ArrowDown", "ArrowDown"],
          "# Packing\n- [ ] Boots\n\n## Camp\n- [ ] Tent\n",
          "!",
          "# Packing\n- [ ] Boots\n\n## Camp\n!- [ ] Tent\n",
        ],
        [
          "# Packing\n- [ ] Boots\n",
          ["Control+End"],
          "# Packing\n- [ ] Boots\n- [ ] Socks\n",
          "- [ ] Tent",
          "# Packing\n- [ ] Boots\n- [ ] Socks\n- [ ] Tent",
        ],
        [
          "# Packing\n",
          ["Control+End"],
          "# Packing\n\n- [ ] Socks",
          "- [ ] Tent",
          "# Packing\n- [ ] Tent\n- [ ] Socks",
        ],
        [
          "# Packing\n- [ ] Boots",
          ["Control+End"],
          "# Packing\n- [ ] Boots\n- [ ] Socks",
          "!",
          "# Packing\n- [ ] Boots!\n- [ ] Socks",
        ],
        [
          "- [ ] Tent\n\n- [ ] Socks\n",
          ["Control+Home", "ArrowDown"],
          "- [ ] Tent\n- [ ] Boots\n\n- [x] Socks\n",
          "Mine.",
          "- [ ] Tent\n- [ ] Boots\nMine.\n- [x] Socks\n",
        ],
        [
          "# Trip\nWe drove to Hilo.",
          ["Control+Home", "ArrowDown", ...Array(8).fill("ArrowRight")],
          "# Trip\nWe drove to Hilo.\nAdded.\n",
          " fast",
          "# Trip\nWe drove fast to Hilo.\nAdded.\n",
        ],
        [
          "- [ ] Tent\n",
          ["Control+Home", ...Array(8).fill("ArrowRight")],
          "- [x] Tent done:2026-12-28\n",
          " two",
          "- [x] Te twont done:2026-12-28\n",
        ],
        [
          "# Packing\n- [ ] Prix\u00a0: 5\u00a0€\n- [ ] Tent",
          ["Control+End"],
          "# Packing\n- [x] Prix\u00a0: 6\u00a0€\n- [ ] Tent",
          " two",
          "# Packing\n- [x] Prix\u00a0: 6\u00a0€\n- [ ] Tent two",
        ],
        [
          "---\nmodified: 2026-12-08\n---\nWe drove to Hilo.\nEnd.\n",
          ["Control+Home", "ArrowDown", "ArrowDown", "ArrowDown", "End"],
          "---\nmodified: 2026-12-09\n---\nWe drove to Hilo.\nEnd.\nAdded.\n",
          " Today.",
          "---\nmodified: 2026-12-09\n---\nWe drove to Hilo. Today.\nEnd.\nAdded.\n",
        ],
        // Neighbouring lines edited, as many as before: each keeps its own caret.
        [
          "- [ ] Boots\n- [ ] Tent\n",
          ["Control+Home", "End"],
          "- [x] Boots done:2026-12-28\n- [x] Tent done:2026-12-28\n",
          " two",
          "- [x] Boots two done:2026-12-28\n- [x] Tent done:2026-12-28\n",
        ],
        [
          "- [ ] Call Ana due:2026-12-28\n- [ ] Pay rent due:2026-12-28\n",
          ["Control+Home", "End"],
          "- [ ] Call Ana due:2026-12-29\n- [ ] Pay rent due:2026-12-29\n",
          " two",
          "- [ ] Call Ana two due:2026-12-29\n- [ ] Pay rent due:2026-12-29\n",
        ],
        // More lines than before: the caret goes to a line's end, never into a checkbox, and a
        // selection becomes a caret, so typing over it never deletes the line that was added.
        [
          "- [ ] Boots\n",
          ["Control+Home", "End"],
          "- [x] Boots\n- [ ] Socks\n",
          " two",
          "- [x] Boots two\n- [ ] Socks\n",
        ],
        [
          "- [ ] Tent\nEnd.\n",
          ["Control+Home", "Shift+End"],
          "- [x] Tent\n- [ ] Socks\nEnd.\n",
          " two",
          "- [x] Tent two\n- [ ] Socks\nEnd.\n",
        ],
        // As many lines as before, but moved up one: the selection becomes a caret on Bob, so typing never deletes Cleo.
        [
          "- [ ] Ana\n- [ ] Bob\n- [ ] Cleo\n",
          ["Control+Home", "Shift+ArrowDown", "Shift+End"],
          "- [x] Bob\n- [x] Cleo\n- [ ] Dan\n",
          " two",
          "- [x] Bob two\n- [x] Cleo\n- [ ] Dan\n",
        ],
        // The caret goes with its task (#764): moved up as another is added, moved down with more lines
        // than before, and a word into it.
        [
          "- [x] Read chapter 3 done:2026-12-28\n- [ ] Read chapter 4",
          ["Control+End"],
          "- [x] Read chapter 4 done:2026-12-28\n- [ ] Read chapter 5",
          " two",
          "- [x] Read chapter 4 two done:2026-12-28\n- [ ] Read chapter 5",
        ],
        [
          "- [ ] Red boots",
          ["Control+End", ...Array(6).fill("ArrowLeft")],
          "- [ ] Socks\n- [x] Red boots",
          " two",
          "- [ ] Socks\n- [x] Red two boots",
        ],
        // A task's words put on fewer lines: the caret stays with the words around it.
        [
          "- [ ] Pack\n  the car\n  and the tent",
          ["Control+Home", "ArrowDown", "End"],
          "- [ ] Pack the car\n  and the tent",
          " two",
          "- [ ] Pack the car two\n  and the tent",
        ],
        // Another task with the same words comes first: the caret stays on its own line, which is as it was.
        ["# Trip\n- [ ] Pills", ["Control+End"], "- [ ] Pills\n# Trip\n- [ ] Pills", " two", "- [ ] Pills\n# Trip\n- [ ] Pills two"],
        // Tasks with the same words, one reworded, or one gone as the next is ticked: the caret stays on its own.
        [
          "## Mon\n- [ ] Gym\n## Tue\n- [ ] Gym",
          ["Control+Home", "ArrowDown", "End"],
          "## Mon\n- [ ] Gym legs\n## Tue\n- [ ] Gym",
          " 45 min",
          "## Mon\n- [ ] Gym 45 min legs\n## Tue\n- [ ] Gym",
        ],
        [
          "## Mon\n- [x] Gym\n## Tue\n- [ ] Gym\n## Wed\n- [ ] Gym",
          ["Control+Home", "ArrowDown", "ArrowDown", "ArrowDown", "End"],
          "## Tue\n- [x] Gym\n## Wed\n- [ ] Gym",
          " 45 min",
          "## Tue\n- [x] Gym 45 min\n## Wed\n- [ ] Gym",
        ],
        // A paragraph added under a task, above the caret's: it stays in its own.
        [
          "- [ ] Trip\n\n  Alpha\n  Beta",
          ["Control+End"],
          "- [ ] Trip\n\n  New\n  Alpha\n  Beta more",
          " two",
          "- [ ] Trip\n\n  New\n  Alpha\n  Beta two more",
        ],
        // The caret's own line is as it was, but its item's lines moved around it, or the same task is
        // now under another parent too: it stays on its line.
        [
          "- [ ] Trip\n  tent\n  boots\n  map ^trip",
          ["Control+Home", "ArrowDown", "ArrowDown", "End"],
          "- [ ] Trip\n  boots\n  stove\n  map ^trip",
          " two",
          "- [ ] Trip\n  boots two\n  stove\n  map ^trip",
        ],
        [
          "- This week\n  - [ ] Gym\n  - [ ] Read\n  - [ ] Call Ana",
          ["Control+Home", "ArrowDown", "End"],
          "- Last week\n  - [ ] Gym\n  - [ ] Read\n  - [ ] Call Ana\n- This week\n  - [ ] Gym",
          " two",
          "- Last week\n  - [ ] Gym two\n  - [ ] Read\n  - [ ] Call Ana\n- This week\n  - [ ] Gym",
        ],
        // A task added between the two selected, or one of them gone: a caret too.
        [
          "- [ ] Boots\n- [ ] Tent\nEnd.",
          ["Control+Home", "Shift+ArrowDown", "Shift+End"],
          "- [ ] Boots\n- [ ] Socks\n- [ ] Tent\nEnd.",
          " two",
          "- [ ] Boots\n- [ ] Socks\n- [ ] Tent two\nEnd.",
        ],
        [
          "- [ ] Boots\n- [ ] Tent\nEnd.",
          ["Control+Home", "Shift+ArrowDown", "Shift+End"],
          "- [x] Tent\nEnd.",
          " two",
          "- [x] Tent two\nEnd.",
        ],
        // Lines deleted: one above the caret, and the caret's own, with a task below it or last in a
        // note with no final newline.
        ["- [ ] Boots\n- [ ] Tent\n", ["Control+Home", "ArrowDown", "End"], "- [ ] Tent\n", " two", "- [ ] Tent two\n"],
        ["- [ ] Boots\n- [ ] Tent\nEnd.", ["Control+Home", "End"], "- [ ] Tent\nEnd.", " two", "- [ ] Tent two\nEnd."],
        ["- [ ] Boots\n- [ ] Tent", ["Control+End"], "- [ ] Boots", " two", "- [ ] Boots two"],
        // A line deleted above a caret at a line's start: the caret stays at that start.
        ["Old plan.\nWe drove to Hilo.\n", ["Control+Home", "ArrowDown"], "We drove to Hilo.\n", "Now. ", "Now. We drove to Hilo.\n"],
        // Lines put in both above and below a blank last line: the caret goes after them.
        [
          "# Packing\n",
          ["Control+End"],
          "# Packing\n- [ ] Tent\n\n- [ ] Socks",
          " two",
          "# Packing\n- [ ] Tent\n\n- [ ] Socks two",
        ],
        // A plain line or a bullet made a task: a caret at a replaced word goes to the line's end, and one
        // at a word that stays keeps before it, never in the new checkbox.
        [
          "ring ana about rent\n- [ ] Tent\n",
          ["Control+Home", ...Array(5).fill("ArrowRight")],
          "- [ ] Call Ana about the rent due:2026-12-30\n- [ ] Tent\n",
          " two",
          "- [ ] Call Ana about the rent two due:2026-12-30\n- [ ] Tent\n",
        ],
        [
          "- Buy milk\n- [ ] Tent\n",
          ["Control+Home", "ArrowRight", "ArrowRight"],
          "- [ ] Buy milk\n- [ ] Tent\n",
          " two",
          "- [ ]  twoBuy milk\n- [ ] Tent\n",
        ],
        // Words or a field put in after a line's trailing space, where the caret is: it goes after them.
        [
          "- [ ] Boots \n- [ ] Tent\n",
          ["Control+Home", "End"],
          "- [ ] Boots due:2026-12-30 \n- [ ] Tent\n",
          "two",
          "- [ ] Boots due:2026-12-30 two\n- [ ] Tent\n",
        ],
        ["- \n- [ ] Tent\n", ["Control+Home", "End"], "- [ ] Buy milk\n- [ ] Tent\n", " two", "- [ ] Buy milk two\n- [ ] Tent\n"],
        ["- [ ] Trip\n  \n", ["Control+Home", "ArrowDown", "End"], "- [ ] Trip\n    - [ ] Boots\n", " two", "- [ ] Trip\n    - [ ] Boots two\n"],
        ["> - [ ] Trip\n>   \n", ["Control+Home", "ArrowDown", "End"], "> - [ ] Trip\n>     - [ ] Boots\n", " two", "> - [ ] Trip\n>     - [ ] Boots two\n"],
        // A line that ends in fields: the caret goes where its words end, so what is typed joins no field (#766).
        ["- [ ] Boots ", ["Control+End"], "- [ ] Boots for Ana due:2026-12-30", "two", "- [ ] Boots for Anatwo due:2026-12-30"],
        ["- [ ] ", ["Control+End"], "- [ ] Buy milk due:2026-12-30", " two", "- [ ] Buy milk two due:2026-12-30"],
        [
          "- [ ] Water plants every:week ",
          ["Control+End"],
          "- [x] Water plants every:week done:2026-12-28",
          " two",
          "- [x] Water plants two every:week done:2026-12-28",
        ],
        ["- [ ] Pack\n  the car ", ["Control+End"], "- [ ] Pack\n  the car ^trip", "two", "- [ ] Pack\n  the cartwo ^trip"],
        // A caret on a line that stays as it was stays there, and one a selection becomes goes before the fields.
        ["- [ ] Tent due:2026-12-30", ["Control+End"], "- [ ] Socks\n- [ ] Tent due:2026-12-30", " two", "- [ ] Socks\n- [ ] Tent due:2026-12-30 two"],
        [
          "- [ ] Boots\n- [ ] Tent due:2026-12-30",
          ["Control+Home", "Shift+ArrowDown", "Shift+End"],
          "- [ ] Boots\n- [ ] Socks\n- [ ] Tent due:2026-12-30",
          " two",
          "- [ ] Boots\n- [ ] Socks\n- [ ] Tent two due:2026-12-30",
        ],
        // With no words, it stays after the field, never in the checkbox.
        ["- [ ] ", ["Control+End"], "- [ ] due:2026-12-30", " two", "- [ ] due:2026-12-30 two"],
        // A value made longer right at the caret: never inside it.
        ["- [ ] Boots priority:high\n", ["Control+Home", "End"], "- [ ] Boots priority:highest\n", " two", "- [ ] Boots two priority:highest\n"],
        ["- [ ] Pills time:09:00\n", ["Control+Home", "End"], "- [ ] Pills time:09:00,21:00\n", " two", "- [ ] Pills two time:09:00,21:00\n"],
        // A changed selection's caret goes to the line it ended on: the ticked one, not the one after it,
        // and an unchanged one below a deleted task. A selection no change touches is still typed over.
        [
          "- [ ] Boots\n- [ ] Tent\n",
          ["Control+Home", "Shift+ArrowDown"],
          "- [x] Boots\n- [ ] Tent\n",
          " two",
          "- [x] Boots two\n- [ ] Tent\n",
        ],
        [
          "- [ ] Boots\n- [ ] Tent\n- [ ] Map\nEnd.",
          ["Control+Home", "Shift+ArrowDown", "Shift+ArrowDown", "Shift+End"],
          "- [ ] Tent\n- [ ] Map\nEnd.",
          " two",
          "- [ ] Tent\n- [ ] Map two\nEnd.",
        ],
        [
          "- [ ] Boots\n- [ ] Tent\n",
          ["Control+Home", "ArrowDown", "Shift+End"],
          "- [ ] Boots\n- [ ] Socks\n- [ ] Tent\n",
          " two",
          "- [ ] Boots\n- [ ] Socks\n two\n",
        ],
      ];
      for (const [initial, moveKeys, synced, typed, afterTyped] of SYNC_CASES) {
        await typeOver(page, initial);
        await saveNote(page);
        await keys(page, ...moveKeys);
        await syncDisk(synced);
        await page.keyboard.type(typed);
        await holds(page, afterTyped);
        // External disk reload resets undo history so Ctrl+Z never alters synced text (e.g. a ticked repeating task).
        await keys(page, "Control+z", "Control+z");
        await holds(page, synced);
      }

      // A line break put in where a sync put the caret before the fields or block id that end its
      // line, by any key or a paste: they stay on it. The caret starts at the text's end, or at ▮, a line's end.
      const syncAtEnd = async (initial, ...syncs) => {
        const [above, below = ""] = initial.split("▮");
        await typeOver(page, above + below);
        await saveNote(page);
        await keys(page, "Control+End", ...below.split("\n").slice(1).flatMap(() => ["ArrowUp", "End"]));
        for (const synced of syncs) await syncDisk(synced);
      };
      const dated = (day) => `- [ ] Call Ana due:2026-12-${day}`;
      const ticked = "- [x] Call Ana done:2026-12-28";
      const nested = [`- [ ] Trip\n${dated(28)}▮\n  - [ ] Ask about rent`, `- [ ] Trip\n${dated(29)}\n  - [ ] Ask about rent`];
      const ENTER_CASES = [
        [[dated(28), dated(29)], "", ["Enter"], `${dated(29)}\n- [ ] Buy milk`],
        [[dated(28), dated(29)], " soon", ["Enter"], "- [ ] Call Ana soon due:2026-12-29\n- [ ] Buy milk"],
        [[dated(28), dated(29), dated(30)], "", ["Enter"], `${dated(30)}\n- [ ] Buy milk`],
        [[dated(28), dated(29)], "", ["Shift+Enter"], `${dated(29)}\nBuy milk`],
        [["# Trip ", "# Trip ^trip"], "", ["Enter"], "# Trip ^trip\nBuy milk"],
        // Fields put in right at the caret, with a task added below or by themselves.
        [["- [ ] Call Ana", `${ticked}\n- [ ] Tent`], "", ["Enter"], `${ticked}\n- [ ] Buy milk\n- [ ] Tent`],
        [["- [ ] Call Ana", `${ticked}\n- [ ] Tent`], "", ["Shift+Enter"], `${ticked}\nBuy milk\n- [ ] Tent`],
        [
          [dated(28), "- [x] Call Ana due:2026-12-28 done:2026-12-28\n- [ ] Tent"],
          "",
          ["Enter"],
          "- [x] Call Ana due:2026-12-28 done:2026-12-28\n- [ ] Buy milk\n- [ ] Tent",
        ],
        [["- [ ] Boots", "- [ ] Boots due:2026-12-30"], "", ["Enter"], "- [ ] Boots due:2026-12-30\n- [ ] Buy milk"],
        // Words synced in before the date the caret was put before.
        [
          [dated(28), dated(29), "- [ ] Call Ana soon due:2026-12-29"],
          "",
          ["Enter"],
          "- [ ] Call Ana soon due:2026-12-29\n- [ ] Buy milk",
        ],
        // Inside a bracket the editor closed, moved out of it, and again after an undo.
        [[dated(28), dated(29)], " (soon", ["Enter"], "- [ ] Call Ana (soon) due:2026-12-29\n- [ ] Buy milk"],
        [[dated(28), dated(29)], " [[Mauna Loa", ["ArrowRight", "ArrowRight", "Enter"], "- [ ] Call Ana [[Mauna Loa]] due:2026-12-29\n- [ ] Buy milk"],
        [[dated(28), dated(29)], "", ["Enter", "Control+z", "Enter"], `${dated(29)}\n- [ ] Buy milk`],
        [[dated(28), dated(29)], " soon", ["Control+z", "Enter"], `${dated(29)}\n- [ ] Buy milk`],
        // Moved in with its subtask, as far as it goes, and back out.
        [[dated(28), dated(29)], "", ["Shift+Tab", "Enter"], `${dated(29)}\n- [ ] Buy milk`],
        [nested, "", ["Tab", "Tab", "Enter"], `- [ ] Trip\n  ${dated(29)}\n  - [ ] Buy milk\n    - [ ] Ask about rent`],
        [nested, "", ["Tab", "Shift+Tab", "Enter"], `- [ ] Trip\n${dated(29)}\n- [ ] Buy milk\n  - [ ] Ask about rent`],
        // The same task under two parents, one ticked: the caret's line is as it was under the other.
        [
          ["- [ ] Mon\n  - [ ] Gym", "- [ ] Mon\n  - [x] Gym done:2026-12-28\n- [ ] Tue\n  - [ ] Gym"],
          "",
          ["Enter"],
          "- [ ] Mon\n  - [x] Gym done:2026-12-28\n- [ ] Tue\n  - [ ] Gym\n  - [ ] Buy milk",
        ],
        // The space before the date deleted: the date is edited, so the line splits as anywhere else.
        [[dated(28), dated(29)], "", ["Delete", "Enter"], "- [ ] Call Ana\n- [ ] Buy milkdue:2026-12-29"],
      ];
      for (const [texts, typed, pressed, after] of ENTER_CASES) {
        await syncAtEnd(...texts);
        await page.keyboard.type(typed);
        await keys(page, ...pressed);
        await page.keyboard.type("Buy milk");
        await holds(page, after);
      }
      await syncAtEnd(dated(28), dated(29));
      await pasteIn(page, { text: " soon\n- [ ] Buy milk" });
      await page.keyboard.type("!");
      await holds(page, "- [ ] Call Ana soon due:2026-12-29\n- [ ] Buy milk!");
      // Redoing Tab puts the caret on the subtask's line, where a paste stays in one piece.
      await syncAtEnd(...nested);
      await keys(page, "Tab", "Control+z", "Control+y");
      await pasteIn(page, { text: "Milk\nEggs" });
      await holds(page, `- [ ] Trip\n  ${dated(29)}\n  Milk\nEggs  - [ ] Ask about rent`);
      // The note saved and synced once more with the caret still in the bracket.
      await syncAtEnd(dated(28), dated(29));
      await page.keyboard.type(" (soon");
      await saveNote(page);
      await syncDisk("- [ ] Call Ana (soon) due:2026-12-29\n- [ ] Tent");
      await keys(page, "Enter");
      await holds(page, "- [ ] Call Ana (soon) due:2026-12-29\n- [ ] \n- [ ] Tent");
      // The engine's marks come while the caret is in the bracket, which is then typed closed.
      await syncAtEnd(dated(28), dated(29));
      await Promise.all([answered(page, "marks", ({ text }) => text.includes("(soon)")), page.keyboard.type(" (soon")]);
      await sleep(100);
      await page.keyboard.type(")");
      await keys(page, "Enter");
      await holds(page, "- [ ] Call Ana (soon) due:2026-12-29\n- [ ] ");
      // A caret the person put there splits the line, as anywhere else.
      await syncAtEnd(dated(28), dated(29));
      await keys(page, "ArrowLeft", "ArrowRight", "Enter");
      await holds(page, "- [ ] Call Ana\n- [ ]  due:2026-12-29");

      // A selection inside text replaced by a sync becomes a caret at its line's end, so the paste throws nothing and splits no word.
      await typeOver(page, "We drove to Hilo today.\n");
      await saveNote(page);
      await keys(page, "Control+Home", ...Array(13).fill("ArrowRight"), "Shift+ArrowRight", "Shift+ArrowRight", "Control+c");
      await syncDisk("We drove to Kona today.\n");
      await keys(page, "Control+v");
      await holds(page, "We drove to Kona today.il\n");

      // Long note (>500 lines): edits at both ends keep scroll position and caret on its line (checked via saved file).
      const body = Array.from({ length: 600 }, (_, i) => `Line ${i + 1}.`).join("\n");
      const longInit = `---\nmodified: 2026-12-08\n---\n${body}\n`;
      await typeOver(page, longInit);
      await saveNote(page);
      await keys(page, "Control+Home", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown", "End");
      await page.evaluate(() => {
        document.querySelector("#note-text .cm-scroller").scrollTop = 3000;
      });
      const { beforeScroll, shownLine } = await (
        await page.waitForFunction(() => {
          const scroller = document.querySelector("#note-text .cm-scroller");
          const box = scroller.getBoundingClientRect();
          const shown = [...document.querySelectorAll("#note-text .cm-line")].find((el) => {
            const r = el.getBoundingClientRect();
            return /^Line \d+\.$/.test(el.textContent) && el.textContent !== "Line 2." && r.top >= box.top && r.bottom <= box.bottom;
          });
          return shown ? { beforeScroll: scroller.scrollTop, shownLine: shown.textContent } : null;
        })
      ).jsonValue();
      assert.ok(beforeScroll > 0, "scrolled down before sync");
      const syncedLine = `${shownLine} synced`;
      const longSync = `---\nmodified: 2026-12-09\n---\n${body.replace(shownLine, syncedLine)}\nTail.\n`;
      writeFileSync(`${EX}/${LOOSE}`, longSync);
      await page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), LOOSE);
      await page.waitForFunction(
        (want) => [...document.querySelectorAll("#note-text .cm-line")].some((el) => el.textContent === want),
        syncedLine,
      );
      const afterScroll = await page.evaluate(async () => {
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        return document.querySelector("#note-text .cm-scroller").scrollTop;
      });
      assert.equal(afterScroll, beforeScroll, "external sync leaves scroll position alone");
      await page.keyboard.type(" OK");
      await saveNote(page);
      assert.equal(file(LOOSE).includes("Line 2. OK\n"), true, "600-line two-end sync keeps caret on Line 2");
      assert.equal(file(LOOSE).startsWith("---\nmodified: 2026-12-09\n---\n"), true);

      // More edits than a diff follows, each line one task on: the caret goes with its task (#764).
      const days = (from, box) => Array.from({ length: 1200 }, (_, i) => `- [${box}] Day ${from + i}`).join("\n");
      await typeOver(page, days(1, " "));
      await saveNote(page);
      await keys(page, "Control+End");
      writeFileSync(`${EX}/${LOOSE}`, days(2, "x"));
      await page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), LOOSE);
      await page.waitForSelector('#note-text .cm-line:has-text("Day 1201")');
      await page.keyboard.type(" two");
      await saveNote(page);
      assert.equal(file(LOOSE), days(2, "x").replace("Day 1200", "Day 1200 two"), "1,200 tasks changed at once keep the caret on its own");

      // The engine's marks: after typing, under edits made before a late answer, and once an input method is done with a word.
      await typeOver(page, "# Hilo 🌋 #trip\n- [ ] Book [[Mauna Loa]] due:2026-12-30 priority:high\nRun `lode #no`, see https://x.org. <!-- [[no]] -->\n\n```\n# [[no]]\n```\n");
      const all = ["heading # Hilo 🌋 #trip", "tag #trip", "marker [ ]", "link [[Mauna Loa]]", "field due:2026-12-30", "field priority:high", "code `lode #no`", "link https://x.org", "code ```", "code # [[no]]", "code ```"];
      await marked(page, all);
      await keys(page, "Control+End");
      await page.keyboard.type("- [x] Pack #gear");
      await marked(page, [...all, "marker [x]", "tag #gear"]);
      await shot(page, "notes-editor-marks", theme);

      const ofText = (want) => [page, "marks", ({ text }) => text === want];
      const failed = await hold(page, "marks", ({ text }) => text.includes("Now "), "no answer");
      const late = await hold(page, "marks", ({ text }) => text === "Go #trip on");
      await Promise.all([asked(...ofText("Go #trip on")), typeOver(page, "Go #trip on")]);
      await keys(page, "Control+Home");
      await Promise.all([asked(...ofText("Now Go #trip on")), page.keyboard.type("Now ")]);
      await late();
      await marked(page, ["tag #trip"]);
      // With no answer from the engine, the marks there still move with the text.
      await keys(page, "Control+Home");
      await Promise.all([answered(...ofText("Hey Now Go #trip on")), page.keyboard.type("Hey ")]);
      await sleep(100);
      await marked(page, ["tag #trip"]);
      await failed();

      // An older answer that comes after a later one is dropped.
      const older = await hold(page, "marks", ({ text }) => text === "Go #a");
      await Promise.all([asked(...ofText("Go #a")), typeOver(page, "Go #a")]);
      await page.keyboard.type(" #b");
      await marked(page, ["tag #a", "tag #b"]);
      await Promise.all([answered(...ofText("Go #a")), older()]);
      await sleep(100);
      await marked(page, ["tag #a", "tag #b"]);

      await typeOver(page, "Go #trip ");
      await marked(page, ["tag #trip"]);
      const ime = await page.context().newCDPSession(page);
      const composed = page.waitForResponse("**/invoke/marks");
      await ime.send("Input.imeSetComposition", { text: "#ひ", selectionStart: 2, selectionEnd: 2 });
      await (await composed).finished();
      await sleep(100);
      await marked(page, ["tag #trip"]);
      // Ended as it stands, the word changes no text: only its end shows the marks that waited.
      await ime.send("Input.insertText", { text: "#ひ" });
      await marked(page, ["tag #trip", "tag #ひ"]);
      await holds(page, "Go #trip #ひ");

      // Empty selection: Ctrl+X, Shift+Delete and Ctrl+C do nothing and leave clipboard intact.
      await typeOver(page, "one\ntwo\nthree\n");
      await keys(page, "Control+Home", "Shift+ArrowRight", "Shift+ArrowRight", "Shift+ArrowRight", "Control+c");
      await keys(page, "ArrowRight", "ArrowDown", "Home", "Control+x", "Shift+Delete", "Control+c");
      await holds(page, "one\ntwo\nthree\n");
      await keys(page, "Control+v");
      await holds(page, "one\nonetwo\nthree\n");
    } finally {
      fixtures();
    }
  },

  async newNote(theme) {
    fixtures();
    const page = await open(theme);
    try {
      await toAgenda(page);
      await keys(page, "N");
      await page.waitForSelector("#new-note-path:focus");
      await page.keyboard.type("Inbox/Loose thought");
      await keys(page, "Enter");
      await page.waitForSelector(".compose .err");
      await mustSee(page, "new-note-exists", theme, {
        "why the note wasn't made": ".compose .err",
        "what lode makes of the name": "#note-goes",
        "how to make it": '.compose .foot .btn:has-text("Make note")',
      });
      await page.fill("#new-note-path", "Trips/Packing");
      const summary = await hold(page, "summary", () => true);
      await Promise.all([page.waitForResponse("**/invoke/create_note"), keys(page, "Enter")]);
      await page.keyboard.type("un");
      assert.equal(await page.locator("#new-note-path").count(), 1, "the dialog keeps the keys until the note is open");
      await summary();
      await page.waitForSelector("#note-text .cm-content:focus");
      await titled(page, "Packing");
      assert.equal(await page.locator("#new-note-path").count(), 0);
      await page.keyboard.type("# Packing\n- [ ] Boots");
      await keys(page, "Control+s");
      await toast(page, "Saved");
      assert.equal(file("Trips/Packing.md"), "# Packing\n- [ ] Boots");
      await shot(page, "new-note-made", theme);
    } finally {
      fixtures();
    }
  },

  async quickSwitcher(theme) {
    // A mine opens on Notes; from any view the switcher jumps to a note or makes one, and never
    // takes unsaved text with it.
    fixtures();
    const page = await open(theme);
    const TYPED = "Not saved yet.";
    const leaving = ".edit-notice .btn.primary:focus";
    /** Opens the switcher with `key`, types `words` and waits for the row it picks to read `first`. */
    const find = async (key, words, first) => {
      await keys(page, key);
      await page.waitForSelector("#switcher-input:focus");
      await page.keyboard.type(words);
      await shows(page, "#switcher .places .selected .t", first);
    };
    const closed = () => page.waitForSelector("#switcher", { state: "detached" });
    try {
      await atNotes(page);
      await sleep(1150);
      assert.deepEqual((await calls()).filter(([cmd]) => cmd === "opened"), [], "auto-picking row 0 at launch doesn't log opened");
      const firstPath = await page.textContent("#note .path");
      // Searching for a word that matches row 0 (already in the pane) logs it once.
      await keys(page, "/");
      await page.waitForSelector("#search:focus");
      await page.keyboard.type("lava");
      assert.deepEqual(await openedCalls(firstPath), [firstPath], "searching onto the already-shown row 0 logs it once");
      await page.click("#nrows .nrow >> nth=0");
      await sleep(1150);
      assert.deepEqual(
        (await calls()).filter(([cmd]) => cmd === "opened").map(([, a]) => a.path),
        [firstPath],
        "clicking row 0 again does not log a second opened",
      );
      await keys(page, "/");
      await page.waitForSelector("#search:focus");
      await page.fill("#search", "krakatoa");
      await titled(page, "Krakatoa");
      assert.deepEqual(await openedCalls("Volcanoes/Krakatoa.md"), [firstPath, "Volcanoes/Krakatoa.md"], "reading a searched note logs opened once");
      await keys(page, "Escape", "Escape");
      await page.waitForFunction(() => document.getElementById("search")?.value === "" && document.activeElement?.id !== "search");
      await mustSee(page, "sidebar", theme, {
        "how to jump to a note": "#quick-open",
        "how to make a note": "#new-note-side",
        "how to add a task": "#new-task",
      });

      // Short windows (minimum 560x420 and half-1080p 1120x480): sidebar scrolls to footer and notes list stays inside viewport.
      for (const [width, height] of [[560, 420], [1120, 480]]) {
        await page.setViewportSize({ width, height });
        const fits = await page.evaluate(() => {
          const side = document.querySelector(".sidebar");
          side.scrollTop = side.scrollHeight;
          const list = document.querySelector("#nrows");
          list.scrollTop = list.scrollHeight;
          const foot = ["#settings-open", "#keys-open"].map((s) => document.querySelector(s).getBoundingClientRect().bottom);
          const last = [...list.querySelectorAll(".nrow")].at(-1).getBoundingClientRect().bottom;
          return { foot, last };
        });
        assert.ok(fits.foot.every((b) => b <= height + 1), `sidebar footer reachable at ${width}x${height}: ${fits.foot}`);
        assert.ok(fits.last <= height + 1, `last note row inside ${width}x${height}: ${fits.last}`);
      }
      await page.setViewportSize({ width: 1280, height: 800 });

      await toAgenda(page);
      const task = await focusedRow(page);
      await find("Control+k", "lava", "Lava");
      await keys(page, "Control+k");
      await closed();
      assert.equal(await focusedRow(page), task, "closed, it gives the keys back");
      await find("Control+k", "lava", "Lava");
      await page.waitForSelector('#switcher .places li .t:text-is("Create “lava”")', { state: "detached" });
      await keys(page, "Enter");
      await shows(page, "#note .path", "Concepts/Lava.md", "exact title beats tag-only ʻAʻā that by_path lists first");
      assert.match(await page.textContent("#note .back"), /Back to Agenda/);

      await find("Control+k", "kilauea", "Kīlauea");
      await page.waitForSelector('#switcher .places li .t:text-is("Create “kilauea”")', { state: "detached" });
      await keys(page, "Escape");
      await closed();

      await find("Control+k", "krak", "Krakatoa");
      await mustSee(page, "quick-switcher", theme, {
        "the words typed": "#switcher-input",
        "the note found": "#switcher .places .selected .t",
        "its folder": "#switcher .places .selected .where",
        "its tags": "#switcher .places .selected .tags",
        "that a note can be made by that name": '#switcher .places li:last-child .t:text-is("Create “krak”")',
      });
      await keys(page, "ArrowDown");
      await shows(page, "#switcher .places .selected .t", "Create “krak”");
      await keys(page, "ArrowDown");
      await shows(page, "#switcher .places .selected .t", "Krakatoa", "ArrowDown wraps to top");
      await keys(page, "Escape");
      await closed();

      await find("Control+p", "Inbox/Quick Note", "Create “Inbox/Quick Note”");
      await keys(page, "Enter");
      await page.waitForSelector("#note-text .cm-content:focus");
      await titled(page, "Quick Note");
      await closed();
      assert.equal(file("Inbox/Quick Note.md"), "");

      await page.keyboard.type(TYPED);
      await find("Control+k", "Lode", "Lode");
      await keys(page, "Enter");
      await page.waitForSelector(leaving);
      await shot(page, "quick-switcher-unsaved", theme);
      await keys(page, "Escape");
      await page.waitForSelector("#note-text .cm-content:focus");
      assert.equal(await textOf(page), TYPED, "Esc keeps the note and its unsaved text");

      await find("Control+k", "../outside", "Create “../outside”");
      await keys(page, "Enter");
      await page.waitForSelector(leaving);
      await page.click('.edit-notice .btn:has-text("Discard")');
      await page.waitForSelector("#switcher .err"); // refused once the text is let go, it opens again to say so
      assert.equal(await page.inputValue("#switcher-input"), "../outside");
      await page.fill("#switcher-input", "../elsewhere");
      await page.waitForSelector("#switcher .err", { state: "detached" });
      await keys(page, "Enter");
      await page.waitForSelector("#switcher .err");
      await mustSee(page, "quick-switcher-refused", theme, {
        "the name typed": "#switcher-input",
        "why the note wasn't made": "#switcher .err",
      });
      assert.equal(existsSync(`${HERE}ws/outside.md`) || existsSync(`${HERE}ws/elsewhere.md`), false);
      assert.equal(file("Inbox/Quick Note.md"), "", "discarded text isn't written");
    } finally {
      fixtures();
    }
  },

  async noteRenameDelete(theme) {
    // A note two others link to, renamed into a new folder and deleted, each undone; and one
    // renamed so that the search it was found by no longer finds it.
    fixtures();
    const TRIP = "Projects/Prospecting Trip.md";
    const MOVED = "Trips/Nevada.md";
    // A link to its own heading, which the count of notes that link to it leaves out.
    appendFileSync(`${EX}/${TRIP}`, "\nBack to [[#Before]].\n");
    const page = await open(theme);
    const before = file(TRIP);
    const button = (name) => page.click(`#note .note-head .btn:text-is("${name}")`);
    /** Waits for the list to hold the note at one path and not at the other, null for neither. */
    const listed = (path, not) =>
      page.waitForFunction(
        ([path, not]) => {
          const paths = [...document.querySelectorAll("#nrows .nrow")].map((row) => row.dataset.path);
          return paths.length && (!path || paths.includes(path)) && !paths.includes(not);
        },
        [path, not],
      );
    try {
      await atNotes(page);
      await openNote(page, TRIP);
      // Seen, left and seen again: the first is a place in the history when the note is renamed.
      await keys(page, "g", "a");
      await page.waitForSelector(".agenda .row");
      await keys(page, "g", "n");
      await titled(page, "Prospecting Trip");
      // Into the note, which then stays in sight where only it or the list fits.
      await keys(page, "Enter");
      await mustSee(page, "note-actions", theme, {
        "which note it is": "#note h1",
        "how to edit it": '#note .note-head .btn:has-text("Edit")',
        "how to open it in Obsidian": '#note .note-head .btn:has-text("Obsidian")',
        "how to open it in the editor": '#note .note-head .btn:has-text("Open in editor")',
        "how to rename or move it": '#note .note-head .btn:text-is("Rename")',
        "how to delete it": '#note .note-head .btn:text-is("Delete")',
      });

      await button("Rename");
      await page.waitForSelector("#rename-note-path:focus");
      assert.equal(await page.inputValue("#rename-note-path"), TRIP.replace(".md", ""));
      assert.equal(await page.textContent(".compose .linked"), "2 notes link to this note. Renaming won't rewrite those links.");
      await page.fill("#rename-note-path", LOOSE);
      await keys(page, "Enter");
      await page.waitForSelector(".compose .err");
      await mustSee(page, "note-rename", theme, {
        "the note's path, to change": "#rename-note-path",
        "that links to it stay as they are": ".compose .linked",
        "why it wasn't renamed": ".compose .err",
        "how to rename it": '.compose .foot .btn:has-text("Rename")',
      });
      await page.fill("#rename-note-path", MOVED.replace(".md", ""));
      await keys(page, "Enter");
      await toast(page, "Renamed");
      await listed(MOVED, TRIP);
      await titled(page, "Nevada");
      assert.equal(file(MOVED), before);
      assert.equal(existsSync(`${EX}/${TRIP}`), false);
      await shot(page, "note-renamed", theme);
      await keys(page, "Alt+ArrowLeft");
      await page.waitForSelector(".agenda .row");
      await keys(page, "Alt+ArrowLeft");
      await titled(page, "Nevada");
      await keys(page, "u");
      await toast(page, "Put back");
      await listed(TRIP, MOVED);
      await titled(page, "Prospecting Trip");
      assert.equal(file(TRIP), before);
      assert.equal(existsSync(`${EX}/${MOVED}`), false);

      await button("Delete");
      await page.waitForSelector(".compose .cancel:focus");
      await mustSee(page, "note-delete", theme, {
        "which note goes": ".compose .which",
        "that others link to it": '.compose .linked:has-text("2 notes link to this note.")',
        "how to keep it": '.compose .foot .btn:has-text("Cancel")',
        "how to delete it": '.compose .foot .btn:has-text("Delete")',
      });
      await keys(page, "Enter");
      await page.waitForFunction(() => !document.querySelector(".compose"));
      assert.equal(file(TRIP), before, "Enter on opening keeps the note");
      await button("Delete");
      await page.click(".compose .btn.danger");
      await toast(page, "Deleted");
      await listed(null, TRIP);
      assert.equal(existsSync(`${EX}/${TRIP}`), false);
      assert.notEqual(await page.textContent("#note h1"), "Prospecting Trip");
      await shot(page, "note-deleted", theme);
      await keys(page, "u");
      await toast(page, "Put back");
      await listed(TRIP, MOVED);
      await titled(page, "Prospecting Trip");
      assert.equal(file(TRIP), before);

      await page.fill("#search", "loose thought");
      await titled(page, "Loose thought");
      await button("Rename");
      await page.fill("#rename-note-path", "Inbox/Colony");
      await keys(page, "Enter");
      await toast(page, "Renamed");
      await listed("Inbox/Colony.md", LOOSE);
      await titled(page, "Colony");
      assert.equal(await page.inputValue("#search"), "", "the search that no longer finds it is cleared");
      await page.fill("#search", "colony");
      await page.waitForFunction(() => document.querySelectorAll("#nrows .nrow").length === 1);
      await page.click("#note h1");
      await keys(page, "u");
      await toast(page, "Put back");
      await titled(page, "Loose thought");
      assert.equal(await page.inputValue("#search"), "", "and so is one that doesn't find it once it is put back");
    } finally {
      fixtures();
    }
  },

  async noteProperties(theme) {
    // Tags and properties changed over the open note, each written to its frontmatter alone and
    // undone; #admin is only in the note's text, so nothing there removes it.
    fixtures();
    const LINES = "Inbox/Lines.md";
    writeFileSync(`${EX}/${LINES}`, "---\nbig: 1234567890123456789\nn: 2.5\nsummary: |\n  one\n  two\n---\n");
    const page = await open(theme);
    const before = file(SEASON);
    const button = (name) => page.click(`#note .prop-line .btn:text-is("${name}")`);
    const removing = (what) => page.click(`#note .props .x[aria-label="Remove ${what}"]`);
    /** Types `words` into the fields shown, one each, and Enter in the last. */
    const type = async (...words) => {
      for (const [i, text] of words.entries()) {
        await page.locator("#note .sect input").nth(i).focus();
        await keys(page, "Control+a");
        await page.keyboard.type(text);
      }
      await keys(page, "Enter");
    };
    /** Waits until the note is read again with these to remove and these values, and checks the file starts with `head`. */
    const reads = async (removable, values, head) => {
      const want = JSON.stringify([removable.map((what) => `Remove ${what}`), values]);
      await page.waitForFunction((want) => {
        const all = (where, of) => [...document.querySelectorAll(`#note .props ${where}`)].map(of);
        return !document.querySelector("#note .sect input") && JSON.stringify([all(".x", (x) => x.ariaLabel), all(".prop-value", (v) => v.textContent.trim())]) === want;
      }, want);
      if (head != null) assert.ok(file(SEASON).startsWith(`---\n${head}\n---\n`), file(SEASON).slice(0, 120));
    };
    const BOARD = "property kanban-plugin";
    try {
      await atNotes(page);
      await openNote(page, SEASON);
      await reads(["#trip", BOARD], ["basic"], "tags: [trip]\nkanban-plugin: basic");
      assert.equal(await page.locator('#note .props .chip:text-is("#admin")').count(), 1, "a tag in the text is shown");

      // Every letter is a shortcut outside a field.
      await button("Tag");
      await type("#junk/i");
      await reads(["#trip", "#junk/i", BOARD], ["basic"], "tags: [trip, junk/i]\nkanban-plugin: basic");
      await button("Property");
      await type("mood", "calm: so far");
      await reads(["#trip", "#junk/i", BOARD, "property mood"], ["basic", "calm: so far"], "tags: [trip, junk/i]\nkanban-plugin: basic\nmood: 'calm: so far'");
      await page.click('#note .prop-value[title="Edit mood"]');
      await type("windy");
      await reads(["#trip", "#junk/i", BOARD, "property mood"], ["basic", "windy"], "tags: [trip, junk/i]\nkanban-plugin: basic\nmood: windy");
      await removing("#trip");
      await reads(["#junk/i", BOARD, "property mood"], ["basic", "windy"], "tags: [junk/i]\nkanban-plugin: basic\nmood: windy");
      assert.equal(await page.locator('#note .props .chip:text-is("#trip")').count(), 1, "the tag is still in the text");
      await removing(BOARD);
      await reads(["#junk/i", "property mood"], ["windy"], "tags: [junk/i]\nmood: windy");

      await button("Property");
      const unchanged = file(SEASON);
      await type("mood", "x");
      await page.waitForFunction(() => document.querySelector(".toast.warn .d")?.textContent.includes("already has a property"));
      assert.equal(await page.textContent(".toast.warn .t"), "Not added: lode can't make this change");
      assert.equal(file(SEASON), unchanged, "adding a property never changes one that is there");
      await page.click(".toast.warn .x");
      await page.waitForFunction(() => !document.querySelector(".toast.warn"));
      await type("two words", "x");
      assert.equal(await page.textContent(".toast.warn .t"), "Not added: lode can't make this change");
      await shot(page, "note-properties", theme);
      assert.equal(await page.inputValue('#note input[aria-label="Property name"]'), "two words", "a refused change stays to be put right");
      await keys(page, "Escape");
      await reads(["#junk/i", "property mood"], ["windy"], "tags: [junk/i]\nmood: windy");

      for (const [removable, values] of [
        [["#junk/i", BOARD, "property mood"], ["basic", "windy"]],
        [["#trip", "#junk/i", BOARD, "property mood"], ["basic", "windy"]],
        [["#trip", "#junk/i", BOARD, "property mood"], ["basic", "calm: so far"]],
        [["#trip", "#junk/i", BOARD], ["basic"]],
        [["#trip", BOARD], ["basic"]],
      ]) {
        await keys(page, "u");
        await reads(removable, values);
      }
      assert.equal(file(SEASON), before, "undone, the note is as it was");

      await openNote(page, LOOSE);
      await shot(page, "note-properties-none", theme);
      const loose = file(LOOSE);
      await button("Tag");
      await type("mars");
      await reads(["#mars"], []);
      assert.equal(file(LOOSE), `---\ntags: [mars]\n---\n${loose}`);
      await keys(page, "u");
      await reads([], []);
      assert.equal(file(LOOSE), loose, "the frontmatter made for the tag goes with it");

      await openNote(page, LINES);
      await reads(["property big", "property n", "property summary"], ["1234567890123456789", "2.5"]); // Text of several lines is changed with Edit.
      // A number is shown and typed over in the note's own digits, whatever JavaScript makes of it.
      for (const [name, held, typed] of [["n", "2.5", "2.50"], ["n", "2.50", "+34600123456"], ["big", "1234567890123456789", "1234567890123456780"]]) {
        await page.click(`#note .prop-value[title="Edit ${name}"]`);
        assert.equal(await page.inputValue("#note .sect input"), held);
        await type(typed);
        await page.waitForFunction(([name, typed]) => document.querySelector(`#note .prop-value[title="Edit ${name}"]`)?.textContent.trim() === typed, [name, typed]);
      }
      assert.ok(file(LINES).startsWith("---\nbig: 1234567890123456780\nn: +34600123456\nsummary"), file(LINES));
    } finally {
      fixtures();
    }
  },

  async editorLists(theme) {
    // Enter and Tab in the lists of a note being edited.
    fixtures();
    const page = await open(theme);
    const before = file(LOOSE);
    /** Presses `list`, then checks the text. */
    const gives = async (want, ...list) => {
      await keys(page, ...list);
      assert.equal(await textOf(page), want, `after ${list.join(", ")}`);
    };
    /** Each a text, the keys pressed at its end, and the text they leave. */
    const CASES = [
      ["* milk", ["Enter"], "* milk\n* "],
      ["1. [ ] pay", ["Enter"], "1. [ ] pay\n2. [ ] "],
      ["- a\n- b", ["Tab", "Tab", "Tab"], "- a\n  - b"],
      ["- a", ["Tab"], "- a"],
      ["Words\n\n- a", ["Tab"], "Words\n\n- a"],
      ["9. a\n10. b\n11. c", ["Tab"], "9. a\n10. b\n    1. c"],
      ["1. a\n   - b\n     - c", ["Shift+Tab"], "1. a\n   - b\n   - c"],
      ["1. a\n   1. b", ["Shift+Tab", "Shift+Tab"], "1. a\n2. b"],
      ["1. a\n   1. b\n   2. c", ["ArrowUp", "Shift+Tab"], "1. a\n2. b\n   1. c"],
      ["- [ ] a\n\t- [ ] b\n\t\t- [ ] c", ["ArrowUp", "Shift+Tab"], "- [ ] a\n- [ ] b\n    - [ ] c"],
      ["- [ ] a\n- [ ] b\n  - [ ] c", ["ArrowUp", "Tab"], "- [ ] a\n  - [ ] b\n    - [ ] c"],
      ["- [ ] a\n\t\t- [ ] b", ["Shift+Tab"], "- [ ] a\n- [ ] b"],
      ["- [ ] a\n\n\t\t- [ ] b", ["Shift+Tab"], "- [ ] a\n\n- [ ] b"],
      ["1. a\n   1. b\n      1. x\n   2. c", ["ArrowUp", "ArrowUp", "Shift+Tab"], "1. a\n2. b\n   1. x\n   2. c"],
      ["1. a\n  - b\n    1. c\n    2. d", ["ArrowUp", "Shift+Tab"], "1. a\n  - b\n  1. c\n     1. d"],
      ["- a\n- b\n  - c1\n  - c2", ["ArrowUp", "Shift+ArrowUp", "Tab"], "- a\n  - b\n    - c1\n    - c2"],
      ["- a\n- b\n  more", ["ArrowUp", "Home", "Shift+ArrowDown", "Tab"], "- a\n  - b\n    more"],
      ["- a\n- b\n  more", ["ArrowUp", "Home", "Shift+ArrowDown", "Tab", "Shift+Tab"], "- a\n- b\n  more"],
      ["- a\n- b\n\t```make\n\tall:\n\t\tcc\n\t```\nafter", [...Array(5).fill("ArrowUp"), "Tab"], "- a\n  - b\n      ```make\n      all:\n      \tcc\n      ```\nafter"],
      ["Packing:\n    - [ ] Tent\n    - [ ] Pegs", ["Tab"], "Packing:\n    - [ ] Tent\n    - [ ] Pegs"],
      ["1. [ ] a\n  1. [ ] b\n    1. [ ] c\n    2. [ ] d", ["ArrowUp", "ArrowUp", "Shift+Tab"], "1. [ ] a\n2. [ ] b\n  1. [ ] c\n  2. [ ] d"],
      ["1. [ ] a\n2. [ ] b\n  1. [ ] c\n    1. [ ] d\n      1. [ ] e", ["ArrowUp", "ArrowUp", "Tab"], "1. [ ] a\n2. [ ] b\n   1. [ ] c\n     1. [ ] d\n        1. [ ] e"],
      ["1. [ ] a\n2. [ ] b\n  1. [ ] c\n    1. [ ] d\n      1. [ ] e", ["Shift+ArrowUp", "Shift+ArrowUp", "Shift+ArrowUp", "Tab"], "1. [ ] a\n   1. [ ] b\n   2. [ ] c\n     1. [ ] d\n        1. [ ] e"],
      ["1. [ ] a\n  1. [ ] b\n    1. [ ] c\n      1. [ ] d\n    2. [ ] e", ["Shift+Tab"], "1. [ ] a\n  1. [ ] b\n    1. [ ] c\n      1. [ ] d\n  2. [ ] e"],
      ["- a\n- b\n\t\t- c\n\t\t\t- d\n\t\t\t- e", ["ArrowUp", "ArrowUp", "Shift+ArrowUp", "Tab"], "- a\n  - b\n          - c\n              - d\n              - e"],
      ["1. [ ] Aaa\n      - [ ] Bbb\n            - [ ] Ccc\n      - [ ] Ddd", ["ArrowUp", "Shift+ArrowUp", "Shift+Tab"], "1. [ ] Aaa\n- [ ] Bbb\n      - [ ] Ccc\n  - [ ] Ddd"],
      ["- a\n- b\n\t\t1. c\n\t\t2. d\n\t\t3. e", ["ArrowUp", "ArrowUp", "Shift+ArrowUp", "Tab"], "- a\n  - b\n          1. c\n          2. d\n          3. e"],
      ["  1. [ ] Aaa\n    1. [ ] Bbb\n      1. [ ] Ccc\n        1. [ ] Ddd\n      2. [ ] Eee", ["ArrowUp", "ArrowUp", "ArrowUp", "Shift+Tab"], "  1. [ ] Aaa\n  2. [ ] Bbb\n      1. [ ] Ccc\n        1. [ ] Ddd\n      2. [ ] Eee"],
    ];
    try {
      await atNotes(page);
      await editNote(page, LOOSE);
      await gives(before, "Tab");
      assert.equal(await inText(page), false, "Tab leaves the text from a line that is no list's");
      for (const [text, pressed, want] of CASES) {
        await typeOver(page, text);
        await keys(page, "Control+End");
        await gives(want, ...pressed);
        assert.equal(await inText(page), true, `the keys stay in the text after ${text}`);
      }

      await typeOver(page, "");
      await page.keyboard.type("(['");
      await holds(page, "(['])");
      await typeOver(page, "");
      await page.keyboard.type("- [x] Boots");
      await gives("- [x] Boots\n- [ ] ", "Enter");
      await page.keyboard.type("Socks");
      await gives("- [x] Boots\n  - [ ] Socks", "Tab");
      await gives("- [x] Boots\n- [ ] Socks", "Control+z");
      await gives("- [x] Boots\n  - [ ] Socks\n  - [ ] ", "Tab", "End", "Enter");
      await gives("- [x] Boots\n  - [ ] Socks\n- [ ] ", "Shift+Tab");
      await gives("- [x] Boots\n  - [ ] Socks\n", "Enter");
      await page.keyboard.type("1. [ ] Tent");
      await keys(page, "Enter", "Tab");
      await page.keyboard.type("Poles");
      const list = "- [x] Boots\n  - [ ] Socks\n1. [ ] Tent\n   1. [ ] Poles";
      await gives(`${list}\n   2. [ ] `, "Enter");
      await page.keyboard.type("Pegs");
      const nested = "- [x] Boots\n  - [ ] Socks\n1. [ ] Tent\n   1. [ ] Poles\n      1. [ ] Pegs";
      await gives(nested, "Tab");
      await gives(`${list}\n   2. [ ] Pegs`, "Shift+Tab");
      await gives("- [x] Boots\n  - [ ] Socks\n1. [ ] Tent\n2. [ ] Poles\n3. [ ] Pegs", "Shift+ArrowUp", "Shift+Tab");
      await gives(`${list}\n   2. [ ] Pegs`, "Tab");
      await shot(page, "editor-lists", theme);
      await keys(page, "Control+s");
      await toast(page, "Saved");
      assert.equal(file(LOOSE), `${list}\n   2. [ ] Pegs`);

      await keys(page, "Escape");
      await page.waitForSelector("#note .page li.task");
      const parents = await page.evaluate(() => {
        const words = (li) => li?.querySelector(".own").textContent.trim() ?? null;
        return [...document.querySelectorAll("#note .page li.task")].map((li) => [words(li), words(li.parentElement.closest("li.task"))]);
      });
      assert.deepEqual(parents, [["Boots", null], ["Socks", "Boots"], ["Tent", null], ["Poles", "Tent"], ["Pegs", "Tent"]], "the page nests what the editor did");
      await shot(page, "editor-lists-read", theme);
    } finally {
      fixtures();
    }
  },

  async editorOffers(theme) {
    // The notes and tags offered while typing in a note.
    fixtures();
    const FALL = `Concepts/${"Ash fall surveys by depth and distance ".repeat(4).trim()}`;
    mkdirSync(`${EX}/${FALL}`);
    writeFileSync(`${EX}/${FALL}/Ashfall C#.md`, "");
    writeFileSync(`${EX}/${FALL}/Ashfall map.md`, "#ore #ore/silver #música\n");
    const page = await open(theme);
    const LIST = "#note-text .cm-tooltip-autocomplete";
    /** Waits for the row picked in the list, once it has the engine's answer, to read `want`. */
    const offers = (want) => shows(page, `${LIST}:not(.cm-tooltip-autocomplete-disabled) [aria-selected]`, want);
    /** Does `act` and checks that nothing is offered once the engine has answered `asks`, each a command and what its arguments match. */
    const offersNothing = async (when, act, ...asks) => {
      await Promise.all([...asks.map(([cmd, match]) => answered(page, cmd, match)), act()]);
      await sleep(100);
      assert.equal(await page.locator(LIST).count(), 0, when);
    };
    const asking = { notes: (words) => ["notes", ({ search }) => search === words], tags: (words) => ["tags", ({ prefix }) => prefix === words] };
    /** Each a text, the keys pressed from its start, the words typed there, the row then picked, the keys that take one, and the text left once a `.` shows the caret. */
    const TAKEN = [
      ["", [], "See [[volc", "Volcanic Explosivity IndexConcepts/", ["Enter"], "See [[Volcanic Explosivity Index]]."],
      ["", [], "[[samples", "SamplesProjects/", ["ArrowDown", "Enter"], "[[Projects/Archive/Samples]]."],
      ["", [], "[[samples", "SamplesProjects/", ["ArrowDown", "ArrowUp", "Enter"], "[[Projects/Samples]]."],
      ["- a\n- b", ["ArrowDown", "End"], " [[krak", "KrakatoaVolcanoes/", ["Tab"], "- a\n- b [[Krakatoa]]."],
      ["ash", [], "[[krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa]].ash"],
      ["[[Old name]] ash", ["ArrowRight", "ArrowRight"], "krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa]]. ash"],
      ["[[Old#Ash|shown]]", ["ArrowRight", "ArrowRight"], "krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa.#Ash|shown]]"],
      ["| [[Old\\|shown]] |", ["ArrowRight", "ArrowRight", "ArrowRight", "ArrowRight"], "krak", "KrakatoaVolcanoes/", ["Enter"], "| [[Krakatoa.\\|shown]] |"],
      ["[[Old|a [b] c]]", ["ArrowRight", "ArrowRight"], "krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa.|a [b] c]]"],
      // The `]]` further on closes other brackets: the prose before it stays.
      ["Trip #12 was long (see [Winchester [2003]]).", [], "[[krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa]].Trip #12 was long (see [Winchester [2003]])."],
      ["The | sign is odd, a[b[0]] end", [], "[[krak", "KrakatoaVolcanoes/", ["Enter"], "[[Krakatoa]].The | sign is odd, a[b[0]] end"],
      // The engine reads no link in these, but the line has its `]]`.
      ["", [], "[^1]: [[", "ʻAʻāConcepts/", ["Enter"], "[^1]: [[ʻAʻā]]."],
      ["[^1]: [[Old]]", Array(8).fill("ArrowRight"), "krak", "KrakatoaVolcanoes/", ["Enter"], "[^1]: [[Krakatoa]]."],
      ["[^1]: [[Old|shown]]", Array(8).fill("ArrowRight"), "krak", "KrakatoaVolcanoes/", ["Enter"], "[^1]: [[Krakatoa.|shown]]"],
      ["| a | b |\n| - | - |\n| [[Old|shown]] | c |", ["ArrowDown", "ArrowDown", ...Array(4).fill("ArrowRight")], "krak", "KrakatoaVolcanoes/", ["Enter"], "| a | b |\n| - | - |\n| [[Krakatoa.|shown]] | c |"],
      // Picked before any letter, while the text holds only `[[]]`.
      ["", [], "[[", "ʻAʻāConcepts/", ["Enter"], "[[ʻAʻā]]."],
      // `Ashfall C#`, first by name, can't be written in a link.
      ["", [], "[[ashfall", `Ashfall map${FALL}/`, ["Enter"], "[[Ashfall map]]."],
      ["", [], "Go #tri", "trip2 notes", ["Enter"], "Go #trip."],
      ["", [], "#CONCEPT/", "concept/ore3 notes", ["ArrowDown", "Enter"], "#concept/volcanic."],
      ["", [], "#musica", "música1 note", ["Enter"], "#música."],
      ["(#journey)", ["ArrowRight", "ArrowRight", "ArrowRight"], "o", "journal3 notes", ["Enter"], "(#journal.)"],
    ];
    /** Each a text, the keys pressed from its start, the words typed there, which offer nothing, and what the engine is asked for them. */
    const NOTHING = [
      ["", [], "a#tri", asking.tags("tri")],
      // Typed without a rest, so the marks on screen don't have the fence yet.
      ["", [], "```\n[[krak", asking.notes("krak")],
      ["", [], "```\n#tri", asking.tags("tri")],
      ["---\nup: \n---\n", ["ArrowDown", "End"], "[[krak", asking.notes("krak")],
      // In full already, though `ore/silver` starts so too.
      ["- a\n- #oe", ["ArrowDown", "End", "ArrowLeft"], "r", asking.tags("ore")],
      ["", [], "Go #ore", asking.tags("ore")],
    ];
    /** Each the words typed until a list shows, the row picked, the last letter and its ask, the keys pressed before its answer, the text once it comes, and the text before it when a key didn't wait. */
    const HELD = [
      ["See [[volca", "Volcanic Explosivity IndexConcepts/", "n", asking.notes("volcan"), ["Enter"], "See [[Volcanic Explosivity Index]]"],
      ["[[sample", "SamplesProjects/", "s", asking.notes("samples"), ["ArrowDown", "Tab"], "[[Projects/Archive/Samples]]"],
      ["Go #or", "ore1 note", "e", asking.tags("ore"), ["Enter"], "Go #ore\n"],
      ["Go #or", "ore1 note", "e", asking.tags("ore"), ["Enter", "Shift", "x"], "Go #ore\nx", "Go #ore\nx"],
      ["See [[kra", "KrakatoaVolcanoes/", "k", asking.notes("krak"), ["Enter", "Shift"], "See [[Krakatoa]]"],
    ];
    const typeAt = async (text, moves, typed) => {
      await typeOver(page, text);
      await keys(page, "Control+Home", ...moves);
      await page.keyboard.type(typed);
    };
    /** Types `letter` over the list on screen, with the answer to its ask held until the function given is called. */
    const typeHeld = async (letter, ask) => {
      const answer = await hold(page, ...ask);
      await Promise.all([asked(page, ...ask), page.keyboard.type(letter)]);
      await page.waitForSelector(`${LIST}-disabled`);
      return answer;
    };
    try {
      await atNotes(page);
      await editNote(page, LOOSE);
      for (const [text, moves, typed, picked, taking, want] of TAKEN) {
        await typeAt(text, moves, typed);
        await offers(picked);
        await keys(page, ...taking);
        await page.keyboard.type(".");
        await holds(page, want);
      }
      for (const [text, moves, typed, ask] of NOTHING) {
        await offersNothing(text + typed, () => typeAt(text, moves, typed), ask, ["marks", ({ text }) => text.includes(typed)]);
      }
      await keys(page, "Enter");
      await holds(page, "Go #ore\n");

      // Keys pressed while the list on screen waits for the engine are kept for its answer.
      for (const [typed, picked, letter, ask, pressed, want, meanwhile] of HELD) {
        await typeAt("", [], typed);
        await offers(picked);
        const before = await textOf(page);
        const answer = await typeHeld(letter, ask);
        await keys(page, ...pressed);
        const now = await textOf(page);
        if (meanwhile) assert.equal(now, meanwhile, `${pressed} doesn't wait for the answer to ${typed}${letter}`);
        else assert.equal(now.length, before.length + 1, `${pressed} waits for the answer to ${typed}${letter}`);
        await answer();
        await holds(page, want);
      }

      // A failed ask offers nothing, and the next key asks again.
      const failed = await hold(page, ...asking.notes("volc"), "no answer");
      await offersNothing("a failed ask", () => typeAt("", [], "[[volc"), asking.notes("volc"));
      await failed();
      await page.keyboard.type("a");
      await offers("Volcanic Explosivity IndexConcepts/");

      await typeAt("", [], "In [[ashfall");
      await offers(`Ashfall map${FALL}/`);
      await shot(page, "editor-offers-long-folder", theme);
      assert.equal(await page.locator(`${LIST} [aria-selected] .cm-completionLabel`).evaluate(cutOff), null, "a long folder leaves the title whole");
      await typeAt("", [], "Tags #vol");
      await offers("volcano-type4 notes");
      await shot(page, "editor-offers-tags", theme);
      await typeAt("", [], "The scale is in [[volc");
      await offers("Volcanic Explosivity IndexConcepts/");
      await mustSee(page, "editor-offers", theme, {
        "the note Enter links to": `${LIST} [aria-selected] .cm-completionLabel`,
        "the folder it is in": `${LIST} [aria-selected] .cm-completionDetail`,
      });

      // Esc closes the list alone, one still waiting for the engine too, then leaves the text.
      await offersNothing("Esc closes the list", () => keys(page, "Escape"));
      assert.equal(await inText(page), true, "Esc over the list stays in the text");
      await page.keyboard.type("a");
      await offers("Volcanic Explosivity IndexConcepts/");
      const answer = await typeHeld("n", asking.notes("volcan"));
      await keys(page, "Enter", "Escape");
      await offersNothing("Esc closes a list waiting for an answer", answer, asking.notes("volcan"));
      assert.equal(await inText(page), true, "Esc over a waiting list stays in the text");
      await keys(page, "Control+s");
      await toast(page, "Saved");
      await keys(page, "Escape");
      await page.waitForSelector("#note .page");
      assert.equal(file(LOOSE), "The scale is in [[volcan]]");

      // With no list on screen yet, Esc leaves the text though the first ask is still out.
      await editNote(page, LOOSE);
      await typeOver(page, "");
      const first = await hold(page, ...asking.notes("v"));
      await Promise.all([asked(page, ...asking.notes("v")), page.keyboard.type("[[v")]);
      assert.equal(await page.locator(LIST).count(), 0, "no list before the first answer");
      await saveNote(page);
      await keys(page, "Escape");
      await page.waitForSelector("#note .page");
      assert.equal(await inText(page), false, "Esc during the first ask leaves the text");
      await first();
    } finally {
      fixtures();
    }
  },

  async editorImages(theme) {
    // Images pasted, and dropped on the window as the app hears it.
    fixtures();
    const page = await open(theme);
    const drag = (name, payload) => page.evaluate(([name, payload]) => window.__harnessEmit(`tauri://drag-${name}`, payload), [name, payload]);
    // Another note embeds it by its name, so each copy gets a name of its own.
    const scale = `${EX}/Volcanoes/vei-scale.png`;
    try {
      await atNotes(page);
      await editNote(page, LOOSE);
      await typeOver(page, "");
      await pasteIn(page, { text: "Basalt\t12", png: "cells.png" });
      await holds(page, "Basalt\t12");
      assert.deepEqual((await calls()).filter(([cmd]) => cmd === "add_image"), [], "a paste with text in it is only its text");
      await keys(page, "Control+a");
      await pasteIn(page, { png: "image.png" });
      await holds(page, "![[image.png]]");
      await keys(page, "Enter");
      await drag("enter", {});
      await mustSee(page, "editor-images-window", theme, { "what a drop does": '#drop p:has-text("image")' });
      await drag("drop", { paths: [scale] });
      const both = "![[image.png]]\n![[vei-scale-2.png]]";
      await holds(page, both);
      await keys(page, "Control+z");
      await holds(page, "![[image.png]]\n");
      await keys(page, "Control+Shift+Z"); // as a keyboard sends it: with `z`, Playwright holds Shift and still sends a small one
      await holds(page, both);

      // Several at once go after the text selected, and one that isn't an image stops none of them.
      await keys(page, "Enter", "Control+a");
      await drag("drop", { paths: [scale, `${EX}/Volcanoes/Eruptions.csv`, scale] });
      const text = `${both}\n![[vei-scale-3.png]]\n![[vei-scale-4.png]]`;
      await holds(page, text);
      await page.waitForFunction(() => document.querySelector(".toast.warn .d")?.textContent.includes("Eruptions.csv isn't an image"));
      await page.click(".toast.warn .x");
      await page.focus("#note-text .cm-content");
      await keys(page, "Control+s");
      await toast(page, "Saved");
      assert.equal(file(LOOSE), text);

      await keys(page, "Escape");
      for (const path of ["Inbox/image.png", "Inbox/vei-scale-2.png", "Inbox/vei-scale-4.png"])
        await page.waitForFunction((path) => {
          const img = document.querySelector(`#note .page img[data-path="${path}"]`);
          return img?.complete && img.naturalWidth > 0;
        }, path);
      await shot(page, "editor-images-read", theme);

      // The note left while the first of two is being saved: neither goes into the note edited next.
      await editNote(page, LOOSE);
      const release = await hold(page, "add_image_file", () => true);
      await drag("drop", { paths: [scale, scale] });
      await keys(page, "Escape");
      await editNote(page, ASH);
      await release();
      await page.waitForFunction(() => document.querySelector(".toast.warn .d")?.textContent === "Kept, but not in the note: Inbox/vei-scale-5.png. Not added: 1 more.");
      await holds(page, file(ASH));
      assert.equal(existsSync(`${EX}/Volcanoes/vei-scale-6.png`), false);

      await drag("drop", { paths: [FRESH] });
      await shows(page, "#ws .path", FRESH, "a folder dropped on a note opens");
      await atNotes(page);
    } finally {
      fixtures();
    }
  },

  async unresolvedLinks(theme) {
    // A link to a note not made yet makes it, from the page, the Links beside it and a task's row.
    fixtures();
    writeFileSync(`${EX}/${LOOSE}`, "See [[Trips/New Note|the packing list]] and [[Later]].\n\n- [ ] Ask about [[Route]] and [[scale.png]] due:2026-12-09\n");
    const page = await open(theme);
    /** Waits for the note made at `path` to be open to edit, and empty. */
    const made = async (path) => {
      await page.waitForSelector("#note-text .cm-content:focus");
      await titled(page, path.split("/").at(-1).replace(".md", ""));
      assert.equal(file(path), "");
      await toast(page, "Made a note");
      assert.equal(await page.locator(".toast.warn").count(), 0, "nothing says the note wasn't made");
    };
    try {
      await toAgenda(page);
      const row = page.locator(".agenda .row", { hasText: "Ask about" });
      await row.locator('.wikilink:text-is("scale.png")').click();
      await toast(page, "No file by this name in the workspace");
      await page.click(".toast.warn .x");
      await page.waitForFunction(() => !document.querySelector(".toast.warn"));
      await row.locator('.wikilink:text-is("Route")').click();
      await made("Route.md");

      await keys(page, "Escape");
      await openNote(page, LOOSE);
      const link = page.locator("#note .page a.unresolved", { hasText: "the packing list" });
      assert.equal(await link.getAttribute("title"), "Create “Trips/New Note”");
      assert.equal(await link.evaluate((a) => a.tabIndex), 0, "Tab reaches the link");
      await shot(page, "links-to-make", theme);
      await link.press("Enter");
      await made("Trips/New Note.md");

      await keys(page, "Escape");
      await openNote(page, LOOSE);
      await page.dblclick('#note .links button.unres:text-is("Later")');
      await made("Later.md");
    } finally {
      fixtures();
    }
  },

  async search(theme) {
    const page = await open(theme);
    await atNotes(page);
    await keys(page, "/");
    await page.waitForSelector("#search:focus");
    await page.keyboard.type("loose");
    await titled(page, "Loose thought");
    // Typed over while a read is out, which ends before the new search's own starts (its wait is the
    // page's clock): the note that read had picked doesn't stay in the pane (#737).
    const changed = () => page.evaluate(() => window.__harnessEmit("workspace-changed", []));
    await whileReading(page, noteAt(LOOSE), changed, async () => {
      await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 1000);
      await page.fill("#search", "krakatoa");
    });
    await sleep(300);
    await page.clock.runFor(50);
    await page.clock.resume();
    await page.waitForFunction(() => document.querySelector(".list-meta")?.textContent.includes("line"));
    await titled(page, "Krakatoa");
    const labels = await page.evaluate(() => [...document.querySelectorAll(".folder-label")].map((l) => l.textContent));
    assert.deepEqual(labels, ["In the text"]);
    assert.equal(await page.textContent(".list-meta > span"), "1 by name · 7 lines in 4 notes");
    const marks = await page.evaluate(() => [...document.querySelectorAll("#nrows mark")].map((m) => m.textContent));
    assert.deepEqual(marks, Array(8).fill("Krakatoa"), "the title and the seven lines mark what was found");
    await shot(page, "notes-search", theme);
    await page.fill("#search", "zzqx");
    await page.waitForSelector(".notes-list .empty");
    await shot(page, "notes-no-results", theme);
    await keys(page, "Escape");
    await page.waitForFunction(() => document.querySelectorAll("#nrows .nrow").length > 20);

    try {
      const put = (name, text) => {
        const path = `Inbox/${name}.md`;
        writeFileSync(`${EX}/${path}`, text);
        return page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), path);
      };
      for (const n of ["za", "zb", "zd"]) await put(n, `# ${n}\nquokka\n`);
      await put("zc", "---\ntags: [quokka]\n---\n# zc\nquokka\n");
      await page.fill("#search", "quokka");
      await page.locator('#nrows .nrow[data-key="Inbox/zc.md"]').click();
      await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "zc");
      await put("zc", "# zc\nquokka\n");
      await page.locator('#nrows .nrow[data-key="Inbox/zc.md"]').waitFor({ state: "detached" });
      assert.equal(await page.textContent("#note h1"), "zc", "losing a name match keeps the note on its text hit");
      await page.locator('#nrows .nrow[data-path="Inbox/zb.md"]').click();
      await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "zb");
      await put("zb", "# zb\n");
      await put("za", "# za\n");
      await page.locator('#nrows .nrow[data-path="Inbox/za.md"]').waitFor({ state: "detached" });
      await page.locator('#nrows .nrow[data-path="Inbox/zb.md"]').waitFor({ state: "detached" });
      // Its opening is logged a second later: waited for, so that it isn't written while `fixtures` makes the mine afresh.
      await Promise.all([answered(page, "opened", (a) => a.path === "Inbox/zc.md"), keys(page, "j")]);
      await titled(page, "zc");
      // Picked while the read that finds its note deleted is out: the pane goes where the pick does.
      const zd = page.locator('#nrows .nrow[data-path="Inbox/zd.md"]');
      rmSync(`${EX}/Inbox/zd.md`);
      await whileReading(page, noteAt("Inbox/zc.md"), changed, () => zd.click());
      await page.waitForSelector('#nrows .nrow.selected[data-path="Inbox/zc.md"]');
      await titled(page, "zc");
      // Nor does the deleted note's own read empty the pane, coming back once the pick has moved on.
      await put("zd", "# zd\nquokka\n");
      await zd.waitFor();
      rmSync(`${EX}/Inbox/zd.md`);
      const late = await hold(page, ...noteAt("Inbox/zd.md"));
      await withPageRead(page, "Inbox/zc.md", changed, () => Promise.all([asked(page, ...noteAt("Inbox/zd.md")), zd.click()]));
      await page.waitForSelector('#nrows .nrow.selected[data-path="Inbox/zc.md"]');
      await Promise.all([answered(page, ...noteAt("Inbox/zd.md")), late()]);
      await sleep(300);
      await titled(page, "zc");
    } finally {
      fixtures();
    }
  },

  async query(theme) {
    const page = await open(theme);
    await atNotes(page);
    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    await shot(page, "query", theme);
    await page.setViewportSize({ width: 900, height: 800 });
    await shot(page, "query-900", theme);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.click(".presets button:text-is('Done this week')");
    await page.waitForFunction(() => document.querySelector(".qjson")?.textContent.includes('"done":{"after"'));
    // The table shows what the last query found until the engine answers this one.
    await page.waitForFunction(() => {
      const rows = [...document.querySelectorAll(".results tbody tr")];
      return rows.length && rows.every((tr) => tr.querySelector('.check[aria-checked="true"]'));
    });
    const done = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(done.sort(), ["Check Krakatoa numbers", "Draw the cross-section #diagram", "Ring the rental place about the 4x4", "Sketch the Subduction Zone diagram #diagram"]);
    await shot(page, "query-done-week", theme);
    await page.click(".presets button:text-is('Open tasks')");
    await keys(page, "/");
    await page.keyboard.type("zzqx");
    await page.waitForSelector(".table-wrap .empty");
    await shot(page, "query-no-results", theme);
    // A day goes into the query as typed: the engine refuses a query that holds one that isn't a day, and the box says why.
    await page.click(".presets button:text-is('Open tasks')");
    await page.waitForSelector(".results tbody tr");
    await page.fill("#q-due-after", "2026-02-30");
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector("#q-why-after") || document.querySelector(".toast .t"));
    await shot(page, "query-bad-day", theme);
    assert.deepEqual(await toastTitles(page), [], "the box says why a day isn't one, not a toast");
    assert.equal(await page.textContent("#q-why-after"), "\"2026-02-30\" isn't a day, YYYY-MM-DD");
    assert.equal(await page.locator(".results tbody tr").count(), 0, "a query the engine refused finds nothing");
    await page.fill("#q-due-after", "2026-02-28");
    await keys(page, "Enter");
    await page.waitForSelector(".results tbody tr");
    assert.equal(await page.locator("#q-why-after").count(), 0, "a day the engine reads takes the mark away");
    // A mark is about the day its box holds: while the engine answers the query Reset, Back or a #tag put in, none is left from the one before.
    const refuse = async () => {
      await page.fill("#q-due-before", "2026-13-01");
      await keys(page, "Enter");
      await page.waitForSelector("#q-why-before");
    };
    const unmarked = async (put) => {
      let letGo;
      const held = new Promise((done) => (letGo = done));
      // Holds the next query only: the route goes once its handler is done, as an unroute would answer the held query itself.
      const hold = async (route) => {
        await held;
        await route.continue();
      };
      await page.route("**/invoke/query", hold, { times: 1 });
      const was = await page.evaluate(() => document.querySelector(".qjson")?.textContent);
      await put();
      await page.waitForFunction((was) => (document.querySelector(".qjson")?.textContent ?? was) !== was, was);
      const seen = [await page.inputValue("#q-due-before"), await page.locator("#q-why-before").count()];
      letGo();
      await page.waitForSelector(".results tbody tr");
      return seen;
    };
    await refuse();
    assert.deepEqual(await unmarked(() => page.click("button:text-is('Reset')")), ["", 0], "Reset leaves no mark from the query before it");
    await page.click(".results tbody button.chip >> nth=0");
    await page.waitForFunction(() => document.querySelector(".qjson").textContent.includes("tag"));
    await refuse();
    assert.deepEqual(await unmarked(() => keys(page, "Escape", "Alt+ArrowLeft")), ["", 0], "Back leaves no mark from the query it left");
    await refuse();
    await keys(page, "Escape", "g", "a");
    await page.waitForSelector(".agenda .row button.chip");
    assert.deepEqual(await unmarked(() => page.click(".agenda .row button.chip >> nth=0")), ["", 0], "a #tag leaves no mark from the query before it");
  },

  async keyboard(theme) {
    const page = await open(theme);
    await atNotes(page);
    const nav = await page.$$eval(".nav button", (all) => all.map((b) => [b.title, b.querySelector(".label").textContent]));
    assert.deepEqual(nav, VIEWS.map(({ name, key }) => [`${name} (g ${key})`, name]));
    await keys(page, "g");
    assert.deepEqual(await page.$$eval("#gpending span", (all) => all.map((s) => s.textContent)), VIEWS.map((v) => `${v.key} ${v.name}`));
    await shot(page, "g-keys", theme);
    await keys(page, "Escape", "?");
    await page.waitForSelector("#keys:not([hidden])");
    const listed = await page.$$eval("#keys .keymap dt", (all) => all.map((dt) => [...[...dt.children].map((k) => k.textContent), dt.nextElementSibling.textContent]));
    assert.deepEqual(listed.slice(0, VIEWS.length), VIEWS.map(({ name, key }) => ["g", key, name]), "the views come first");
    assert.equal(await page.evaluate(() => document.querySelectorAll("#task-keys dt").length), 11, "every action on a task, Add subtask among them");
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
    await page.waitForSelector("#fr-err span");
    // The engine's words, as the app shows them: the CLI adds none of its own.
    assert.equal(await page.textContent("#fr-err span"), `There's no folder at ${process.env.HOME}/No such folder.`);
    await shot(page, "first-run-error", theme);
    // The app goes by the refusal's kind, not its words.
    const release = await hold(page, "open_workspace", () => true, { unopened: "nothing", why: "Reworded." });
    await keys(page, "Enter");
    await shows(page, "#fr-err span", "Reworded.", "the engine's words, whatever they are");
    assert.equal(await page.locator('#fr-err button:text-is("Make it a mine")').count(), 1, "offered by kind, not by words");
    await release();
    // docs/mine.md's rows that open nothing, each in its own words.
    // Only the folder the engine calls `nothing` can be made a mine.
    for (const [folder, says, name, offered = 0] of [
      [VAULT, "is an Obsidian vault", "first-run-vault"],
      [`${HERE}ws/broken`, "/.lode.toml:2 isn't valid TOML", "first-run-broken"],
      [`${HERE}ws/old`, "put back format = 1", "first-run-old"],
      [`${HERE}ws/plain`, "Run lode init on it", "first-run-plain", 1],
    ]) {
      await page.fill("#fr-path", folder);
      await keys(page, "Enter");
      await page.waitForFunction((says) => document.getElementById("fr-err").textContent.includes(says), says);
      assert.equal(await page.locator('#fr-err button:text-is("Make it a mine")').count(), offered, name);
      await shot(page, name, theme);
    }
    await page.fill("#fr-path", EMPTY);
    await keys(page, "Enter");
    await page.waitForSelector(".empty h2");
    assert.equal(await page.textContent(".empty h2"), "No notes in this folder yet");
    await shot(page, "empty-workspace", theme);
    const { reads } = JSON.parse(spawnSync(LODE, ["summary", EMPTY], { encoding: "utf8" }).stdout);
    for (const { id, key } of VIEWS) {
      await keys(page, "g", key);
      await page.waitForSelector(`#main[data-view="${id}"] .empty`);
      assert.ok((await page.textContent("#main .empty p")).trim().startsWith(reads), `${id} says what lode reads in the engine's words`);
    }
    await shot(page, "empty-map", theme);
  },

  async tick(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.match(await page.textContent(".dest"), /Inbox\.md/);
    assert.match(await page.textContent(".dest"), /new note/);
    await keys(page, "Enter");
    assert.equal(await page.textContent(".compose .err b"), "Not added: type what needs doing first.");
    await page.keyboard.type("Call the observatory about the permit due:2026-12-10 #trip");
    await shot(page, "new-task", theme);
    await keys(page, "Enter");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Added");
    assert.match(await page.textContent(".toast .d"), / to Inbox /, "the inbox by the name the picker gives it");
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
    assert.equal((await page.textContent(".places li")).trim(), "Inbox Inbox.md");
    await findPlace(page, "field doing");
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

    await page.click(".pill.quiet");
    await page.waitForSelector(".agenda .row.unstarted");
    await pickRow(page, "Walk the old Ophir workings");
    await keys(page, "a");
    await page.waitForSelector("#new-text:focus");
    await shows(page, ".compose .inherits", "Inherits Hide until Tue 15 Dec");
    await openPill(page, "Do on", ".compose");
    await page.keyboard.type("tom");
    await keys(page, "Enter");
    await shows(page, ".compose .inherits", "Inherits Hide until Thu 10 Dec", "never past its own Do on day");
    await shot(page, "new-task-subtask", theme);
    const release = await hold(page, "starts_under", () => true);
    await page.keyboard.type("Sub one");
    await keys(page, "Shift+Enter");
    await page.waitForFunction(() => document.querySelector(".compose .parent strong")?.textContent === "Sub one");
    await shows(page, ".compose .inherits", null, "a level down, no day until the engine answers for it");
    await release();
    await shows(page, ".compose .inherits", "Inherits Hide until Tue 15 Dec");
    const failing = await hold(page, "starts_under", () => true, { error: "io", why: "No mine is open" });
    await openPill(page, "Do on", ".compose");
    await page.keyboard.type("tom");
    await keys(page, "Enter");
    await toast(page, "No mine is open");
    await shows(page, ".compose .inherits", null, "no day when lode can't say");
    assert.equal((await toastTitles(page)).filter((t) => t === "No mine is open").length, 1, "said once");
    await failing();
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".compose"));
  },

  async goesTo(theme) {
    fixtures();
    writeFileSync(`${EX}/.lode.toml`, 'format = 1\ninbox = "Journal/Virginia City field season {date}"\ndate = "dddd D MMMM YYYY"\n');
    const page = await open(theme);
    await toAgenda(page);
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.textContent(".dest"), "InboxJournal/Virginia City field season Wednesday 9 December 2026.mdnew note");
    assert.equal(await page.textContent(".compose .pills + .tip"), "The inbox is today's daily note, unless you pick another place.");
    await mustSee(page, "goes-to", theme, {
      "the destination button holds its wrapped text": ".compose button.dest",
      "where the task goes, by name": ".compose .dest .t",
      "the whole path of the note it goes in": ".compose .dest .path",
      "that the note is a new one": ".compose .dest .tag",
    });
  },

  async refusedInbox(theme) {
    const page = await openRefused(theme);
    const journal = readdirSync(`${EX}/Journal`);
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
    await pickPlace(page, "field doing");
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
  },

  async settings(theme) {
    const page = await openRefused(theme);
    await keys(page, ",");
    await page.waitForSelector(".settings-form");
    const kind = (name) => page.getAttribute(`[aria-label="Inbox kind"] button:has-text("${name}")`, "aria-pressed");
    assert.equal(await page.inputValue("#set-inbox"), "Journal/{date}");
    assert.equal(await kind("Daily note"), "true");
    assert.equal(await page.inputValue("#set-date"), "Do MMMM YYYY", "the date lode refuses, there to fix");
    assert.match(await page.textContent(".settings-err"), /\S/);
    assert.equal(await page.isDisabled(".settings-save-row .btn.primary"), true);
    await shot(page, "settings-refused", theme);

    await page.fill("#set-date", "D MMMM YYYY");
    const preview = (path) => page.waitForFunction((path) => document.querySelector(".settings-preview .mono")?.textContent === path, path);
    await preview("Journal/9 December 2026.md");
    await page.click(".settings-save-row .btn.primary");
    await page.waitForFunction(() => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent === "Mine settings saved"));
    assert.equal(file(".lode.toml"), '# by hand\nformat = 1\ninbox = "Journal/{date}"\ndate = "D MMMM YYYY"\n');
    await page.waitForFunction(() => !document.querySelector(".toast.warn"), null, { timeout: 2000 });

    // A single note: lode's own inbox, and no date to set.
    await page.click('[aria-label="Inbox kind"] button:has-text("Single note")');
    await preview("Inbox.md");
    assert.equal(await page.inputValue("#set-inbox"), "Inbox.md");
    assert.equal(await kind("Single note"), "true");
    await page.waitForFunction(() => !document.querySelector("#set-date"));
    await shot(page, "settings", theme);

    // A single note lode refuses says why, and offers no date: the date isn't the trouble.
    await page.fill("#set-inbox", "/Inbox");
    await page.waitForFunction(() => document.querySelector(".settings-err")?.textContent.includes('it starts with "/"'));
    assert.equal(await page.locator("#set-date").count(), 0);

    // The app's tab offers the themes and views the app has, from its answer.
    await page.click("[role=tab]:text-is('App')");
    const themes = page.locator("[aria-labelledby=set-theme] button");
    assert.deepEqual(await themes.allTextContents(), ["System", "Light", "Dark"]);
    assert.equal(await themes.first().getAttribute("aria-pressed"), "true");
    assert.equal(await page.textContent("#set-start-view .ui-select-value"), "Notes");
    await shot(page, "settings-app", theme);

    // An inbox that isn't a string: Settings says lode refuses it, and saves lode's own over it.
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".settings"));
    writeFileSync(`${EX}/.lode.toml`, "format = 1\ninbox = 5\n");
    await keys(page, ",");
    await page.waitForFunction(() => document.querySelector(".settings-err")?.textContent.includes("Inbox is a path in quotes"));
    assert.equal(await page.inputValue("#set-inbox"), "Inbox.md");
    assert.equal(await page.locator("#set-date").count(), 0);
    await shot(page, "settings-not-a-string", theme);
    await page.click(".settings-save-row .btn.primary");
    await page.waitForFunction(() => !document.querySelector(".settings-err"));
    assert.equal(file(".lode.toml"), "format = 1\n");

    // A date that isn't a string on a single-note inbox still shows the Date format row it will replace.
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".settings"));
    writeFileSync(`${EX}/.lode.toml`, "format = 1\ndate = 5\n");
    await keys(page, ",");
    await page.waitForFunction(() => document.querySelector(".settings-err")?.textContent.includes("Date is a format in quotes"));
    assert.equal(await page.locator("#set-date").count(), 1);
    await page.click(".settings-save-row .btn.primary");
    await page.waitForFunction(() => !document.querySelector(".settings-err"));
    assert.equal(file(".lode.toml"), "format = 1\n");
  },

  async dates(theme) {
    fixtures();
    const SEASON = "Inbox/Field Season.md";
    const before = file(SEASON);
    const page = await open(theme);
    await toAgenda(page);
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    assert.equal(await pillShows(page, "Deadline"), "Sat 12 Dec", "the day the task is due");
    assert.equal(await pillShows(page, "Do on"), "Do on", "a day it hasn't shows the pill's name");
    assert.match(await writes(page), /No change yet/);
    await pill(page, "Deadline").focus();
    await keys(page, "Enter");
    await page.waitForSelector(`${POP} .typed input:focus`);
    assert.equal(await page.getAttribute(`${POP} [aria-pressed="true"]`, "data-day"), "2026-12-12", "the month shows the day it has");
    await shot(page, "dates-month", theme);
    await page.keyboard.type("tom");
    assert.equal(await said(page), "Thu 10 Dec");
    await keys(page, "ArrowDown");
    assert.equal(await focused(page), "Thursday 10 December 2026", "the month is a key away, on the day typed");
    await keys(page, "ArrowDown", "PageDown");
    assert.equal(await page.textContent(`${POP} .month-name`), "January 2027");
    assert.equal(await focused(page), "Sunday 17 January 2027");
    await keys(page, "PageUp", "ArrowUp");
    assert.equal(await focused(page), "Thursday 10 December 2026");
    await keys(page, "Enter");
    await page.waitForFunction(() => !document.querySelector(".ui-popover"));
    assert.equal(await pillShows(page, "Deadline"), "Thu 10 Dec");
    assert.ok(await onSave(page), "a day picked with a key hands the keys to Save");
    await openPill(page, "Time");
    assert.equal(await focused(page), "Time");
    await page.keyboard.type("9-10:15");
    assert.equal(await said(page), "From 09:00 to 10:15 · 1 h 15 min");
    await keys(page, "Enter");
    await page.waitForFunction(() => !document.querySelector(".ui-popover"));
    assert.equal(await pillShows(page, "Time"), "09:00-10:15");
    await openPill(page, "Repeat");
    await page.click(`${POP} .units button:text-is("Weekly")`);
    assert.equal(await unitPicked(page), "Weekly");
    assert.equal(await page.inputValue(`${POP} input[aria-label="Every how many weeks"]`), "1");
    assert.deepEqual(await pressed(page), ["Thursday"], "a weekly repeat falls on its day's own weekday");
    await page.click(`${POP} .days [aria-label="Monday"]`);
    assert.deepEqual(await pressed(page), ["Monday", "Thursday"]);
    await typeUntil(page, "2027-01-31");
    assert.equal(await writes(page, " .plain"), "Deadline Thu 10 Dec · 09:00–10:15 · every week on Monday, Thursday until Sun 31 Jan 2027");
    assert.equal(await page.isVisible(".when .writes .tok"), false, "the fields as written wait folded until asked for");
    assert.deepEqual(await tokens(page), ["time:09:00-10:15", "every:week-on-monday,thursday", "until:2027-01-31", "due:2026-12-10"]);
    const weekly = ["Mon 14 Dec 09:00", "Thu 17 Dec 09:00", "Mon 21 Dec 09:00", "until Sun 31 Jan 2027"];
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    await typeUntil(page, "2026-12-20");
    const ending = ["Mon 14 Dec 09:00", "Thu 17 Dec 09:00", "then no more"];
    assert.deepEqual(await nextOnes(page, ending), ending);
    await typeUntil(page, "2027-01-31");
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    await mustSee(page, "dates-picker", theme, {
      "the Until date as typed": `${POP} input[aria-label="Repeats until"]`,
      "the day lode reads it as": `${POP} .row .read`,
    });
    await closePop(page);
    assert.equal(await pillShows(page, "Repeat"), "every week on Monday, Thursday", "the rule in lode's words");
    await saveWhen(page);
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent.startsWith("Deadline Thu 10 Dec"));
    assert.equal(await page.textContent(".toast .t"), "Deadline Thu 10 Dec · 09:00–10:15 · every week on Monday, Thursday until Sun 31 Jan 2027");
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
    await toAgenda(page);
    await pickRow(page, "Review the eruption timeline board");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    assert.equal(await pillShows(page, "Do on"), "Wed 9 Dec");
    assert.equal(await pillShows(page, "Repeat"), "every week", "the task's rule in lode's words");
    await openPill(page, "Repeat");
    assert.equal(await unitPicked(page), "Weekly");
    assert.deepEqual(await pressed(page), ["Wednesday"]);
    const weekly = ["Wed 16 Dec", "Wed 23 Dec", "Wed 30 Dec"];
    assert.deepEqual(await nextOnes(page, weekly), weekly);
    for (const [unit, rule, next] of [
      ["Daily", "every:day", ["Thu 10 Dec", "Fri 11 Dec", "Sat 12 Dec"]],
      ["Weekdays", "every:weekday", ["Thu 10 Dec", "Fri 11 Dec", "Mon 14 Dec"]],
      ["Monthly", "every:month", ["Sat 9 Jan 2027", "Tue 9 Feb 2027", "Tue 9 Mar 2027"]],
      ["Yearly", "every:year", ["Thu 9 Dec 2027", "Sat 9 Dec 2028", "Sun 9 Dec 2029"]],
    ]) {
      await page.click(`${POP} .units button:text-is("${unit}")`);
      assert.deepEqual(await tokens(page), [rule], unit);
      assert.deepEqual(await nextOnes(page, next), next, unit);
    }
    // The pill's words answer the rule on screen: none while the engine's answer is out, nor once it
    // can't. One ask gives them and what saving writes (#671).
    const asks = async () => (await calls()).filter(([command]) => command === "when_writes").length;
    const before = await asks();
    const release = await hold(page, "when_writes", () => true);
    await page.click(`${POP} .units button:text-is("Monthly")`);
    await shows(page, pillAt("Repeat"), "…", "no words of the rule before while lode words this one");
    await release();
    await shows(page, pillAt("Repeat"), "every month");
    assert.deepEqual(await tokens(page), ["every:month"]);
    assert.equal(await asks(), before + 1, "one ask for the pill and the Saves line");
    const failing = await hold(page, "when_writes", () => true, { error: "io", why: "No mine is open" });
    await page.click(`${POP} .units button:text-is("Yearly")`);
    await shows(page, pillAt("Repeat"), "No mine is open", "the pill says lode couldn't word it");
    await failing();
    await page.click(`${POP} .units button:text-is("Monthly")`);
    const on = await page.evaluate(() => [...document.querySelectorAll('.ui-popover[data-state="open"] .months button')].map((b) => b.textContent));
    assert.deepEqual(on, ["the 9th", "the 2nd Wednesday"], "a monthly repeat falls on its day's date, or its weekday in the month");
    await page.click(`${POP} .months button:text-is("the 2nd Wednesday")`);
    assert.deepEqual(await tokens(page), ["every:month-on-the-2nd-wednesday"]);
    const monthly = ["Wed 13 Jan 2027", "Wed 10 Feb 2027", "Wed 10 Mar 2027"];
    assert.deepEqual(await nextOnes(page, monthly), monthly);
    await page.click(`${POP} .units button:text-is("Weekly")`);
    await page.fill(`${POP} input[aria-label="Every how many weeks"]`, "2");
    assert.deepEqual(await tokens(page), ["every:2-weeks"]);
    const fortnightly = ["Wed 23 Dec", "Wed 6 Jan 2027", "Wed 20 Jan 2027"];
    assert.deepEqual(await nextOnes(page, fortnightly), fortnightly);
    await page.check(`${POP} .toggle input`);
    assert.deepEqual(await tokens(page), ["every:2-weeks-when-done"]);
    await shows(page, pillAt("Repeat"), "every 2 weeks when done", "when done in lode's words too");
    await closePop(page);
    const dayFails = await hold(page, "when_writes", () => true, { error: "io", why: "No mine is open" });
    await openPill(page, "Deadline");
    await page.keyboard.type("+3");
    await keys(page, "Enter");
    await shows(page, ".when .writes .bad", "No mine is open");
    assert.equal(await pillShows(page, "Repeat"), "every 2 weeks when done", "the rule's words stand when the ask for a day fails");
    await dayFails();
    await openPill(page, "Time");
    for (const [typed, line] of [
      ["22-6", "From 22:00 to 06:00 the next day · 8 h"],
      ["9, 9", "At 09:00"],
      ["9-9", "Try 9:30, 9-10:15 or 9, 21"],
    ]) {
      await typeTime(page, typed);
      assert.equal(await said(page), line, typed);
    }
    await closePop(page);
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));

    await pickRow(page, "Check the ash advisory");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    assert.equal(await pillShows(page, "Repeat"), "every month on the 1st and 15th");
    assert.match(await writes(page), /No change yet/);
    await openPill(page, "Repeat");
    assert.equal(await unitPicked(page), null, "a rule the picker can't build picks no unit");
    assert.equal(await page.textContent(`${POP} .written`), "Repeats “every month on the 1st and 15th”, as written. Pick how it repeats to change it.");
    const twiceMonthly = ["Tue 15 Dec", "Fri 1 Jan 2027", "Fri 15 Jan 2027"];
    assert.deepEqual(await nextOnes(page, twiceMonthly), twiceMonthly, "lode follows the rule the picker can't build");
    await closePop(page);
    const nextOut = await hold(page, "preview_repeat", () => true);
    await openPill(page, "Repeat");
    assert.deepEqual(await nextOnes(page, twiceMonthly), twiceMonthly, "opened again, the next days stand while lode answers");
    await nextOut();
    await closePop(page);
    await openPill(page, "Deadline");
    const dayOut = await hold(page, "when_writes", () => true);
    await page.keyboard.type("+3");
    await keys(page, "Enter");
    await shows(page, pillAt("Deadline"), "Sat 12 Dec");
    assert.equal(await pillShows(page, "Repeat"), "every month on the 1st and 15th", "the rule's words stand while only a day changes");
    await dayOut();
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
    await toAgenda(page);
    await keys(page, "n");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.locator(".compose .pill.set").count(), 0, "a new task has no day, time or repeat until one is picked");
    await page.keyboard.type("Call the observatory about the permit priority:high");
    await openPill(page, "Deadline", ".compose");
    await page.click(`${POP} .quick button:text-is("Tomorrow")`);
    await page.waitForFunction(() => !document.querySelector(".ui-popover"));
    assert.equal(await pillShows(page, "Deadline", ".compose"), "Thu 10 Dec");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await page.inputValue("#new-text"), "Call the observatory about the permit priority:high", "a pick hands the keys back to the words, as they were");
    await openPill(page, "Deadline", ".compose");
    await page.click(`${POP} button[aria-label='Next month']`);
    assert.equal(await page.textContent(`${POP} .month-name`), "January 2027");
    await page.click(`${POP} button[aria-label='Friday 15 January 2027']`);
    assert.equal(await pillShows(page, "Deadline", ".compose"), "Fri 15 Jan 2027");
    // Enter while the engine still reads the day typed puts that day once it is read.
    await openPill(page, "Deadline", ".compose");
    let read;
    const reading = new Promise((done) => (read = done));
    await page.route("**/invoke/read_day", (route) => reading.then(() => route.continue()), { times: 1 });
    await typeDay(page, "2026-12-24");
    await keys(page, "Enter");
    read();
    await page.waitForSelector("#new-text:focus", { timeout: 2000 }).catch(() => {});
    assert.equal(await pillShows(page, "Deadline", ".compose"), "Thu 24 Dec", "Enter waits for the engine's reading of the latest text");
    await openPill(page, "Deadline", ".compose");
    for (const [typed, day] of [
      ["tod", "Wed 9 Dec"],
      ["+3", "Sat 12 Dec"],
      ["+2w", "Wed 23 Dec"],
      ["+1m", "Sat 9 Jan 2027"],
      ["wknd", "Sat 12 Dec"],
      ["next week", "Mon 14 Dec"],
      ["wed", "Wed 16 Dec"],
      ["2026-12-24", "Thu 24 Dec"],
      ["2026-02-30", "Try tod, tom, fri, +3 or 2026-12-24"],
      ["fri", "Fri 11 Dec"],
    ]) {
      await typeDay(page, typed);
      assert.equal(await said(page), day, typed);
    }
    assert.ok((await calls()).some(([command, args]) => command === "read_day" && args.text === "2026-12-24"), "the engine reads a day typed as YYYY-MM-DD");
    await keys(page, "Enter");
    await page.waitForSelector("#new-text:focus");
    assert.equal(await pillShows(page, "Deadline", ".compose"), "Fri 11 Dec");
    await openPill(page, "Time", ".compose");
    await page.keyboard.type("9, 21");
    assert.equal(await said(page), "Twice a day: 09:00 and 21:00");
    await keys(page, "Enter");
    await page.waitForSelector("#new-text:focus");
    await openPill(page, "Repeat", ".compose");
    await page.click(`${POP} .units button:text-is("Daily")`);
    assert.equal(await unitPicked(page), "Daily");
    const twice = ["Fri 11 Dec 21:00", "Sat 12 Dec 09:00", "Sat 12 Dec 21:00"];
    assert.deepEqual(await nextOnes(page, twice), twice);
    await shot(page, "dates-new-task", theme);
    await closePop(page);
    const pills = () => Promise.all(["Deadline", "Time", "Repeat"].map((name) => pillShows(page, name, ".compose")));
    assert.deepEqual(await pills(), ["Fri 11 Dec", "09:00, 21:00", "every day"]);
    await openPill(page, "Time", ".compose");
    await page.keyboard.type("10");
    await closePop(page);
    assert.deepEqual(await pills(), ["Fri 11 Dec", "09:00, 21:00", "every day"], "Esc keeps what was picked before");
    await page.focus("#new-text");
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
    await page.waitForSelector(".dialog.when");
    assert.equal(await pillShows(page, "Deadline"), "Deadline");
    // All by keys: the pill, the day typed, then Enter on Save.
    await pill(page, "Deadline").focus();
    await keys(page, "Enter");
    await page.waitForSelector(`${POP} .typed input:focus`);
    await page.keyboard.type("tom");
    const saving = await hold(page, "when_writes", () => true);
    await keys(page, "Enter", "Enter");
    await shows(page, pillAt("Deadline"), "Thu 10 Dec");
    assert.equal(await page.locator(".dialog.when").count(), 1, "Save waits for the engine's answer to the day just put");
    await saving();
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Deadline Thu 10 Dec");
    assert.match(file(JOURNAL), /\n- \[ \] Find a source for the 1980 death toll #source due:2026-12-10\n/);
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file(JOURNAL), before);

    await keys(page, "g", "q");
    await page.waitForSelector(".results tbody tr");
    await pickRow(page, "Renew the travel insurance");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    assert.equal(await pillShows(page, "Deadline"), "Sat 5 Dec");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
    // Save, then Esc while the engine's answer is out: closed, and the app goes on once it comes.
    const late = await hold(page, "when_writes", () => true);
    await pickRow(page, "Renew the travel insurance");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    await saveWhen(page);
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
    await late();
    await sleep(200);
    await page.waitForFunction(() => true, null, { timeout: 2000 });
  },

  async whenRoundTrip(theme) {
    fixtures();
    const page = await open(theme);
    await atNotes(page);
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
    // As the app does it: a task's When as the engine read it (format.js whenOf), asked what saving it writes.
    const back = await page.evaluate(async ([lines, NONE]) => {
      const invoke = window.__TAURI__.core.invoke;
      const out = [];
      for (const [i, fields] of lines.entries()) {
        const { item } = await invoke("create", { req: { place: null, text: `Round trip ${i} ${fields}` } });
        out.push((await invoke("when_writes", { item: null, when: { ...NONE, ...item.when } })).set.join(" "));
      }
      return out;
    }, [lines, NONE]);
    assert.deepEqual(back, lines, "each line's fields as the engine reads them back, written again, are the fields");
  },

  async rewrite(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await toAgenda(page);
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
    await toAgenda(page);
    await pickRow(page, "Draft the VEI comparison table");
    await keys(page, "m");
    await page.waitForSelector("#pick-filter:focus");
    const first = await page.evaluate(() => [...document.querySelectorAll(".places li")].slice(0, 4).map((li) => li.textContent.trim()));
    assert.deepEqual(first, ["2026-12-08 Journal/", "H1 Tuesday 8 December", "H2 Tasks", "H2 Ideas"], "its own note comes first");
    await shot(page, "move-picker", theme);
    await pickPlace(page, "field to do");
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

  async pickerRace(theme) {
    // The picker while the engine's answers are slow, out of order or failed: the keys act only on
    // the answer to the words typed (PlacePickerDialog.svelte's `answered`, answer.svelte.js).
    fixtures();
    const season = file("Inbox/Field Season.md");
    const page = await open(theme);
    await toAgenda(page);
    const rows = () => page.evaluate(() => [...document.querySelectorAll(".places li")].map((li) => li.textContent.trim()));
    const picking = () => page.evaluate(() => Boolean(document.querySelector(".picker")));
    const toasted = (title) => page.evaluate((title) => [...document.querySelectorAll(".toast .t")].filter((t) => t.textContent === title).length, title);
    // Holds the answer to the next ask until `letGo`; `seen` gives the words asked, and `answer`
    // lets it go and waits until the page has it and has drawn.
    const holdNext = async () => {
      let letGo, asked;
      const gate = new Promise((done) => (letGo = done));
      const seen = new Promise((done) => (asked = done));
      const hold = async (route) => {
        asked(route.request().postDataJSON().request.words);
        await gate;
        await route.continue();
      };
      await page.route("**/invoke/places", hold, { times: 1 });
      const answer = async () => {
        const words = await seen;
        const done = page.waitForEvent("requestfinished", (r) => r.url().endsWith("/invoke/places") && r.postDataJSON().request.words === words);
        letGo();
        await done;
        await page.evaluate(() => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn))));
      };
      return { letGo, seen, answer };
    };
    const openPicker = async () => {
      await pickRow(page, "Draft the VEI comparison table");
      await keys(page, "m");
      await page.waitForSelector("#pick-filter:focus");
      await sleep(400); // the picker's own ask as it opens has been answered
    };

    // An answer to earlier words, arriving last, is never drawn.
    await openPicker();
    let held = await holdNext();
    await findPlace(page, "field to do");
    assert.equal(await held.seen, "f", "the ask held is the first word typed");
    await held.answer();
    assert.equal((await rows()).length, 2, "the late answer to `f` is not drawn over `field to do`'s");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".picker"));

    // The arrow and Enter, pressed while the answer to the words typed is out, act on that answer.
    await openPicker();
    await page.keyboard.type("field");
    await page.waitForFunction(() => document.querySelectorAll(".places li").length > 2);
    held = await holdNext();
    await page.fill("#pick-filter", "field to do");
    assert.equal(await held.seen, "field to do");
    await keys(page, "ArrowDown", "Enter");
    await sleep(500);
    assert.equal(await picking(), true, "Enter waits for the answer");
    assert.equal(file("Inbox/Field Season.md"), season, "nothing moved yet");
    held.letGo();
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Moved");
    assert.match(await page.textContent(".toast .d"), /to Field Season › To do/, "the arrow and Enter acted on the answer to `field to do`");
    await keys(page, "u");
    await page.waitForFunction(() => document.querySelector(".toast .t")?.textContent === "Put back");
    assert.equal(file("Inbox/Field Season.md"), season);

    // A failed ask is told once, and Enter does nothing while it stands; the next words answered, it moves.
    await openPicker();
    await page.route("**/invoke/places", (route) => route.fulfill({ json: { err: "places broke" } }), { times: 1 });
    await page.fill("#pick-filter", "field to do");
    await page.waitForFunction(() => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent === "places broke"));
    await keys(page, "ArrowDown", "Enter");
    await sleep(500);
    assert.equal(await picking(), true, "Enter does nothing on a failed ask");
    assert.equal(await toasted("places broke"), 1, "told once");
    assert.equal(file("Inbox/Field Season.md"), season);
    await page.keyboard.type(" ");
    await sleep(500);
    await keys(page, "ArrowDown", "Enter");
    await page.waitForFunction(() => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent === "Moved"));
    await keys(page, "u");
    await page.waitForFunction(() => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent === "Put back"));
    assert.equal(file("Inbox/Field Season.md"), season);
  },

  async reorder(theme) {
    fixtures();
    const before = file("Inbox/Field Season.md");
    const page = await open(theme);
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
    await pickRow(page, "Pack the gas masks");
    await keys(page, "Delete");
    await toast(page, "Task cancelled");
    await page.click(".toast button:has-text('Show cancelled')");
    await page.waitForFunction(() => document.querySelector(".qjson")?.textContent.includes('"cancelled"'));
    await page.waitForSelector(".results tbody tr");
    const found = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(found.sort(), ["Buy a second tripod", "Pack the gas masks #trip", "Visit a working mine", "Watch the Super Pit's daily blast live"]);
    assert.equal(await page.textContent('.builder .seg[aria-label="Status"] button[aria-pressed="true"]'), "Cancelled");
    await shot(page, "cancelled-in-query", theme);
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file("Inbox/Field Season.md"), before, "undo works by its key once its notice is gone");
    await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 3);
  },

  async noticesStay(theme) {
    fixtures();
    const page = await open(theme);
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
    await page.locator(".agenda .row", { hasText: "Pack the gas masks" }).click({ button: "right" });
    await page.waitForSelector(".menu");
    assert.deepEqual(await menuLabels(page), [
      "Tickx",
      "Add subtaska",
      "Edit the wordsr",
      "Dates and repeatd",
      "Move to a note or headingm",
      "Move up in its noteAlt↑",
      "Move down in its noteAlt↓",
      "Cancel taskDel",
      "Delete task and its subtasksShiftDel",
    ]);
    await shot(page, "row-menu", theme);
    await page.click('.menu [role="menuitem"]:has-text("Cancel")');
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
    const box = '.agenda .row:has-text("Add photos of the 2010 ash plume") .check';
    assert.equal(await page.textContent(box), "?", "the box shows its symbol, not an empty todo box");
    assert.match(await page.getAttribute(box, "title"), /^Todo\. lode can't know what \[\?\] means/, "and says why before a tick");
    await mustSee(page, "refused-symbol-box", theme, { "the symbol of a box lode won't tick": `${box} .symbol` });
    await page.click(box, { button: "right" });
    await page.waitForSelector(".menu");
    assert.equal((await menuLabels(page))[0], "Add subtaska", "no Tick in the menu of a task lode won't tick");
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".menu"));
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
    await atNotes(page);
    await editNote(page, LOOSE);
    await page.keyboard.type("Unsaved. ");
    const mine = readFileSync(`${EX}/.lode.toml`, "utf8");
    writeFileSync(`${EX}/.lode.toml`, "format = 2\n");
    const refused = spawnSync(LODE, ["find", EX], { encoding: "utf8" });
    writeFileSync(`${EX}/.lode.toml`, mine);
    assert.equal(refused.status, 2, "a mine whose .lode.toml says format = 2 opens nothing");
    const unopened = JSON.parse(refused.stdout);
    // The app drops the mine before it says so, so a change still being read as it closes fails:
    // that says nothing over the first-run screen.
    await fetch(`${ORIGIN}/harness/reset`, { method: "POST", body: "{}" });
    await page.evaluate((unopened) => {
      window.__harnessEmit("workspace-changed", []);
      window.__harnessEmit("workspace-closed", unopened);
    }, unopened);
    await page.waitForSelector("#firstrun:not([hidden])");
    await sleep(300);
    assert.deepEqual(await toastTitles(page), [], "no toast over the closed mine's words");
    assert.equal(await page.inputValue("#fr-path"), EX, "the folder is there to open again once it's fixed");
    assert.equal(await page.textContent("#fr-err"), unopened.why);
    assert.equal(await page.isHidden("#app"), true, "nothing of the closed mine stays on screen");
    assert.equal(await page.isHidden("#fr-cancel"), true, "no way back into a closed mine");
    await mustSee(page, "closed", theme, { "which note's unsaved text is kept": '#firstrun .edit-notice:has-text("Loose thought")' });
    assert.equal(await holdsReload(page), true, "a reload would lose the text kept");

    const asking = "#firstrun .edit-notice .btn.primary:focus";
    const closes = () => page.evaluate(() => window.__harnessClose());
    assert.equal(await closes(), false, "the window stays open over the text kept");
    await page.waitForSelector(asking);
    await mustSee(page, "closed-asking", theme, {
      "which note's text would be lost": '#firstrun .edit-notice:has-text("Loose thought")',
      "a way to stay": '#firstrun .edit-notice .btn:has-text("Keep open")',
      "a way to close": '#firstrun .edit-notice .btn:has-text("Close anyway")',
    });
    await page.click('#firstrun .btn:has-text("Keep open")');
    await page.waitForSelector("#fr-path:focus");
    assert.equal(await page.locator("#firstrun .edit-notice .btn").count(), 0, "Keep open puts the question away");
    assert.equal(await page.evaluate(() => Boolean(window.__harnessClosed)), false, "and the window stays");
    await closes();
    await page.click('#firstrun .btn:has-text("Close anyway")');
    await page.waitForFunction(() => window.__harnessClosed);

    // Another mine is open: the text is still kept, and closing asks over that mine.
    await page.fill("#fr-path", NESTED);
    await page.click('#firstrun button:text-is("Open")');
    await page.waitForSelector("#firstrun", { state: "detached" });
    assert.equal(await page.textContent("#ws .path"), NESTED);
    assert.equal(await closes(), false, "another mine open doesn't let the text go");
    await page.waitForSelector(asking);
    await keys(page, "Escape");
    await page.waitForSelector("#firstrun", { state: "detached" });

    // A second mine stops opening with unsaved text: both mines' texts are kept and named.
    await editNote(page, "Trip.md");
    await page.keyboard.type("Second. ");
    await fetch(`${ORIGIN}/harness/reset`, { method: "POST", body: "{}" });
    await page.evaluate((unopened) => window.__harnessEmit("workspace-closed", unopened), unopened);
    await page.waitForSelector("#firstrun:not([hidden])");
    const notice = await page.textContent("#firstrun .edit-notice");
    assert.ok(notice.includes("Loose thought") && notice.includes("Trip"), "both held notes are named");
    assert.equal(await closes(), false, "closing asks over both held notes");
    await page.waitForSelector(asking);
    const askText = await page.textContent("#firstrun .edit-notice");
    assert.ok(askText.includes("Loose thought") && askText.includes("Trip"), "close prompt names both held notes");
    await page.click('#firstrun .btn:has-text("Keep open")');
    await page.waitForSelector("#fr-path:focus");

    // Reopening the first mine restores its text; the second stays held until its mine reopens too.
    await page.fill("#fr-path", EX);
    await page.click('#firstrun button:text-is("Open")');
    await page.waitForSelector("#note-text");
    assert.equal(await textOf(page), `Unsaved. ${file(LOOSE)}`, "the first mine's unsaved text is back");
    await page.click('#note .note-head .btn:has-text("Done")');
    await page.click('.edit-notice .btn:has-text("Discard")');
    await page.waitForSelector("#note-text", { state: "detached" });
    assert.equal(await closes(), false, "the second mine's text is still held");
    await page.waitForSelector(asking);
    assert.equal(await page.inputValue("#fr-path"), NESTED, "the second mine is pre-filled to reopen");

    await page.click('#firstrun button:text-is("Open")');
    await page.waitForSelector("#note-text");
    assert.ok((await textOf(page)).startsWith("Second. "), "the second mine's unsaved text is back");
    await page.click('#note .note-head .btn:has-text("Done")');
    await page.click('.edit-notice .btn:has-text("Discard")');
    await page.waitForSelector("#note-text", { state: "detached" });
    assert.equal(await closes(), true, "nothing is kept once both texts are back and let go");
  },

  async leftOut(theme) {
    fixtures();
    writeFileSync(`${NESTED}/Plans/Week.md`, "# Week\n\n- [ ] Weigh the samples due:2026-12-10\n");
    // Opened from a folder in the mine, it is the mine that opens, as in the app.
    const page = await open(theme, { startup: `${NESTED}/Plans` });
    await atNotes(page);
    const opened = await page.evaluate(() => ["#ws .name", "#ws .path"].map((s) => document.querySelector(s).textContent));
    assert.deepEqual(opened, ["nested", NESTED]);
    const sub = "2 notes in 1 folder · Their notes, Their vault have their own .lode.toml or .obsidian/, so they're left out";
    assert.equal(await page.textContent(".view-head .sub"), sub);
    await shot(page, "left-out", theme);

    // A folder that leaves the mine while Agenda shows its task.
    await keys(page, "g", "a");
    await page.waitForFunction(() => document.querySelector(".agenda")?.textContent.includes("Weigh the samples"));
    writeFileSync(`${NESTED}/Plans/.lode.toml`, "format = 1\n");
    await page.evaluate(() => window.__harnessEmit("workspace-changed", [{ event: "rescanned" }]));
    await page.waitForFunction(() => document.querySelector(".agenda")?.textContent.includes("Weigh the samples") === false);
    const left = "Plans, Their notes, Their vault have their own .lode.toml or .obsidian/, so they're left out";
    assert.equal(await page.textContent(".view-head .sub"), `Wednesday 9 December 2026 · ${left}`);
    await mustSee(page, "left-out-agenda", theme, {
      "which folders' tasks aren't here, and why": ".view-head .sub",
    });
  },

  async refusedField(theme) {
    fixtures();
    writeFileSync(`${EX}/${SEASON}`, file(SEASON).replace("#trip due:2026-12-12", "#trip every:fortnightly due:2026-12-12"));
    writeFileSync(`${EX}/${PLAN}`, file(PLAN).replace("time:16:00-16:30 scheduled:2026-12-09", "time:16:00-16:30 scheduled:2026-12-09 priority:urgent due:friday"));
    const before = file(SEASON);
    const why = `lode can't follow the repeat rule "every fortnightly": lode doesn't read "fortnightly" there`;
    const page = await open(theme);
    await toAgenda(page);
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
    // The refusal offers the engine's fix, and undo puts the word back.
    assert.deepEqual(await toastActs(page), ["Remove every", "Open in editore"]);
    await page.click('.toast.warn button:text-is("Remove every")');
    await toast(page, "Removed every");
    assert.equal(file(SEASON), before.replace(" every:fortnightly", ""));
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(SEASON), before);

    await keys(page, "g", "q");
    await page.click(".presets button:text-is('Problems')");
    await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 3);
    const found = await page.evaluate(() => [...document.querySelectorAll(".results tbody .t-text")].map((t) => t.textContent));
    assert.deepEqual(found.sort(), [
      'Find the tide tables [source:: almanac]due:fridaydue is a day, YYYY-MM-DD, and "friday" isn\'t one',
      `Pack the gas masks #tripevery:fortnightly${why}`,
      'Test the camp stovepriority:urgentpriority is highest, high, medium, low or lowestdue:fridaydue is a day, YYYY-MM-DD, and "friday" isn\'t one',
    ]);
    await shot(page, "refused-field-query", theme);
    // Two fields to fix: one from the row menu, with undo; then both offered by the refusal.
    const planned = file(PLAN);
    await page.locator(".results tbody tr", { hasText: "Test the camp stove" }).click({ button: "right" });
    await page.waitForSelector(".menu");
    assert.deepEqual((await menuLabels(page)).slice(0, 3), ["Remove priority", "Remove due", "Add subtaska"], "the fixes first, and no Tick");
    await page.click('.menu [role="menuitem"]:has-text("Remove priority")');
    await toast(page, "Removed priority");
    assert.equal(file(PLAN), planned.replace(" priority:urgent", ""), "one field fixed, the other left as written");
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), planned);
    await pickRow(page, "Test the camp stove");
    await keys(page, "x");
    await page.waitForSelector(".toast.warn");
    await mustSee(page, "refused-field-fixes", theme, {
      "why lode refused": ".toast.warn .d",
      "every way past it": ".toast.warn .acts",
    });
    assert.deepEqual(await toastActs(page), ["Remove priority", "Remove due", "Open in editore"], "a fix for each field, in the order written");
    await page.click(".toast.warn .x");
    await keys(page, "g", "d");
    await page.waitForSelector(".dayview .block");
    const block = '.dayview .block:has-text("Test the camp stove")';
    const whys = 'priority:urgent: priority is highest, high, medium, low or lowest\ndue:friday: due is a day, YYYY-MM-DD, and "friday" isn\'t one';
    assert.equal(await page.getAttribute(`${block} .problems`, "title"), whys, "one icon for both words, whose title says them and why");
    await mustSee(page, "refused-field-day", theme, {
      "a half-hour block's own words": `${block} .text`,
      "its time": `${block} .when .mono`,
      "that lode can't trust a field of it": `${block} .problems`,
    });

    await keys(page, "g", "a");
    await page.waitForSelector(".agenda .row");
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    await openPill(page, "Repeat");
    await page.click(`${POP} .units button:text-is("Weekly")`);
    assert.deepEqual(await tokens(page), ["every:week"]);
    await closePop(page);
    await saveWhen(page);
    const titled = (start) => [...document.querySelectorAll(".toast .t")].some((t) => t.textContent.startsWith(start));
    await page.waitForFunction(titled, "Deadline Sat 12 Dec");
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
    await toAgenda(page);
    await pickRow(page, "Add photos of the 2010 ash plume");
    await keys(page, "Enter");
    await page.waitForSelector("#note .page li.task");
    await checkOf(page, "Add photos of the 2010 ash plume").click();
    await page.waitForSelector(".toast.warn");
    assert.deepEqual(await toastTitles(page), ["Not ticked: lode can't make this change"]);
    assert.match(await page.textContent(".toast.warn .d"), /can't know what \[\?\] means/);
    assert.equal(await checkOf(page, "Add photos of the 2010 ash plume").textContent(), "?", "the page's box shows its symbol too");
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
      await atNotes(page);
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
      // Launch picked the first link row (Hydrothermal Vent); clicking its own note row still logs opened once.
      await page.locator('#nrows .nrow[data-key="Concepts/Hydrothermal Vent.md"]').click();
      assert.deepEqual(await openedCalls("Concepts/Hydrothermal Vent.md"), ["Concepts/Hydrothermal Vent.md"]);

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

      const rowToFix = (title) => page.locator("#nrows .nrow", { hasText: "could be" }).filter({ hasText: title });
      const changed = (path, text) => {
        writeFileSync(`${EX}/${path}`, text);
        return page.evaluate((path) => window.__harnessEmit("workspace-changed", [{ kind: "note-changed", path }]), path);
      };
      const fix = async (title, folder = "Concepts") => {
        const path = `${folder}/${title}.md`;
        await changed(path, file(path).replace("[[Lode", "[[Concepts/Lode"));
        await rowToFix(title).waitFor({ state: "detached" });
      };
      await rowToFix("Hydrothermal Vent").click();
      await titled(page, "Hydrothermal Vent");
      await fix("Hydrothermal Vent");
      assert.deepEqual(await toFix(), notes.filter((note) => note !== "Hydrothermal Vent").map((note) => `${note}: ${could}`));
      assert.equal(await page.textContent("#note h1"), "Hydrothermal Vent", "the page stays on the note whose link was fixed");
      assert.equal(await page.evaluate(() => document.activeElement?.id), "nrows", "focus stays on the list between rows");
      await shot(page, "links-fixed", theme);
      await keys(page, "j");
      await titled(page, "Porphyry Copper"); // j goes on to the next link to fix

      await page.click('#note .links .either button:text-is("Concepts/Lode.md")');
      await titled(page, "Lode");
      await fix("Porphyry Copper");
      await page.click("#note .back");
      await titled(page, "Porphyry Copper"); // back on the note left, though its row is gone
      await keys(page, "j");
      await titled(page, "Lode links");

      await rowToFix("Kalgoorlie").click();
      await titled(page, "Kalgoorlie");
      await fix("Kalgoorlie", "Mines");
      await fix("Comstock Lode", "Mines");
      await keys(page, "j");
      await titled(page, "Potosí"); // fixing an earlier link too doesn't shift j past the next one

      await changed("Mines/Mount St. Helens.md", "# Mount St. Helens\n");
      await rowToFix("2026-11-05").click();
      await titled(page, "2026-11-05");
      await page.click('#note .links .either button:text-is("Mines/Mount St. Helens.md")');
      await titled(page, "Mount St. Helens");
      assert.match(await page.textContent("#note .back"), /Back to “2026-11-05”/);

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

  async rowLinks(theme) {
    // A row draws the parts the engine read in the task's words: a link out of the mine opens in
    // the browser, a link into it opens its note, and code holds no link.
    const ROWS = `${EX}/Inbox/Row links.md`;
    const ALERTS = "https://www.usgs.gov/programs/VHP";
    writeFileSync(ROWS, `- [ ] Check [the alert levels](${ALERTS}) for [[Kīlauea]] #trip \`[[not a link]]\`\n`);
    try {
      const page = await open(theme);
      await atNotes(page);
      await keys(page, "g", "q");
      await page.waitForSelector(".results tbody tr");
      await keys(page, "/");
      await page.keyboard.type("alert levels");
      await page.waitForFunction(() => document.querySelectorAll(".results tbody tr").length === 1);
      const words = ".results tbody tr .t-text";
      assert.equal(await page.textContent(words), "Check the alert levels for Kīlauea #trip [[not a link]]");
      assert.equal(await page.textContent(`${words} code`), "[[not a link]]");
      const out = page.locator(`${words} .wikilink`, { hasText: "the alert levels" });
      assert.equal(await out.getAttribute("title"), ALERTS);
      await shot(page, "row-links", theme);
      await out.click();
      const opened = async () => (await calls()).filter(([command]) => command === "open_url").map(([, args]) => args.url);
      for (let i = 0; i < 40 && !(await opened()).length; i++) await sleep(50);
      assert.deepEqual(await opened(), [ALERTS], "a link out of the mine opens in the browser");
      assert.deepEqual(await toastTitles(page), [], "and no toast says the link isn't in the note");
      await page.locator(`${words} .wikilink`, { hasText: "Kīlauea" }).click();
      await page.waitForFunction(() => document.querySelector("#note h1")?.textContent === "Kīlauea");
    } finally {
      rmSync(ROWS);
    }
  },

  async rawHtml(theme) {
    const page = await open(theme);
    await atNotes(page);
    await keys(page, "/");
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
    await pickPlace(page, "field to do");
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
    assert.equal((await menuLabels(page))[0], "Tickx");
    await keys(page, "Escape");
  },

  async narrow(theme) {
    const page = await open(theme, { width: 640, height: 720 });
    await atNotes(page);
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
    await toAgenda(page);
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
    await page.waitForSelector(".dialog.when");
    await openPill(page, "Time");
    await page.keyboard.type("9");
    assert.equal(await said(page), "At 09:00");
    await keys(page, "Enter", "Enter");
    await toast(page, "Do on Wed 9 Dec · 09:00");
    assert.match(file(PLAN), /- \[ \] Buy fuel for the camp stove scheduled:2026-12-09 time:09:00\n/);
    await page.waitForFunction(() => [...document.querySelectorAll(".dayview .block")].some((b) => b.textContent.includes("Buy fuel")));
    await keys(page, "u");
    await toast(page, "Put back");
    assert.equal(file(PLAN), before);
  },

  async datesTab(theme) {
    const page = await open(theme);
    await toAgenda(page);
    await pickRow(page, "Pack the gas masks");
    await keys(page, "d");
    await page.waitForSelector(".dialog.when");
    assert.equal(await focused(page), "Do on", "the picker opens on its first pill");
    const means = [];
    for (const name of ["Do on", "Deadline", "Hide until"]) {
      await openPill(page, name);
      means.push(await page.textContent(`${POP} .means`));
      await closePop(page);
    }
    assert.deepEqual(means, ["Do on · Shows in Agenda & Day", "Deadline · Turns red if missed", "Hide until · Hidden until this day"], "each day says what it means");
    await openPill(page, "Time");
    assert.equal(await page.getAttribute(`${POP} input[aria-label="Time"]`, "placeholder"), "9:30, 9-10:15, 9, 21");
    await closePop(page);
    // Tab goes through the pills in order, then to Save.
    await page.focus('.dialog.when [data-pill="Do on"] .pill-main');
    const order = [await focused(page)];
    for (let i = 0; i < 5; i++) {
      await keys(page, "Tab");
      order.push(await focused(page));
    }
    assert.deepEqual(order, ["Do on", "Deadline: Sat 12 Dec", "Clear Deadline", "Hide until", "Time", "Repeat"]);
    await keys(page, "Tab");
    assert.ok(await onSave(page));
    await pill(page, "Deadline").focus();
    await keys(page, "Enter");
    await page.waitForSelector(`${POP} .typed input:focus`);
    await page.keyboard.type("tom");
    await keys(page, "ArrowDown");
    assert.equal(await focused(page), "Thursday 10 December 2026", "the month is a key away from the day typed");
    await keys(page, "ArrowRight", "Enter");
    assert.equal(await pillShows(page, "Deadline"), "Fri 11 Dec");
    assert.ok(await onSave(page));
    await keys(page, "Shift+Tab", "Shift+Tab");
    assert.equal(await focused(page), "Time");
    await keys(page, "Enter");
    await page.waitForSelector(`${POP} input[aria-label="Time"]:focus`);
    await page.keyboard.type("9");
    assert.equal(await said(page), "At 09:00");
    await keys(page, "Enter");
    assert.ok(await onSave(page), "Enter in the time hands the keys to Save too");
    await keys(page, "Shift+Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "As written in the note", "with a change to save, the fields as written are a key away");
    await keys(page, "Shift+Tab");
    assert.equal(await focused(page), "Repeat");
    await keys(page, "Enter");
    await page.waitForSelector(POP);
    // Repeat by keys alone: Tab to a unit, Enter picks it, and Tab reaches "After completion"
    // and "Repeats until" after it.
    const tabTo = async (what, is) => {
      for (let i = 0; i < 20; i++) {
        if (await page.evaluate(is)) return;
        await keys(page, "Tab");
      }
      assert.fail(`Tab never reached ${what} in Repeat`);
    };
    await tabTo("Weekdays", () => document.activeElement.textContent.trim() === "Weekdays");
    await keys(page, "Enter");
    assert.equal(await page.evaluate(() => document.activeElement.getAttribute("aria-pressed")), "true", "Enter picks the unit");
    await tabTo("After completion", () => document.activeElement.closest("label")?.textContent.includes("After completion") ?? false);
    await tabTo("Repeats until", () => document.activeElement.getAttribute("aria-label") === "Repeats until");
    await closePop(page);
    await page.click(".when .writes summary");
    assert.deepEqual(await tokens(page), ["time:09:00", "every:weekday", "due:2026-12-11"]);
    await shot(page, "dates-tab", theme);
    await keys(page, "Escape");
    await page.waitForFunction(() => !document.querySelector(".dialog.when"));
  },

  async counts(theme) {
    const page = await open(theme);
    await toAgenda(page);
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
    await atNotes(page);
    await keys(page, "/");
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await toAgenda(page);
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
    await atNotes(page);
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
    await keys(page, "Control+k");
    await page.waitForSelector("#switcher-input:focus");
    await page.keyboard.type("krak");
    await shows(page, "#switcher .places .selected .t", "Krakatoa");
    await keys(page, "Enter");
    await page.waitForSelector("#notes.has-note #note .back");
    await titled(page, "Krakatoa");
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
    await atNotes(page);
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
    assert.match(stats[4], /^Streak\s*\d+ days?longest \d+$/);
    await shot(page, "history", theme);
    await page.setViewportSize({ width: 640, height: 900 });
    await shot(page, "history-640", theme);
    const wide = await page.$eval("#main .scroll", (el) => el.scrollWidth - el.clientWidth);
    assert.equal(wide, 0, "the calendar fits 640 wide without scrolling sideways");
  },

  async historyQuiet(theme) {
    const page = await open(theme);
    await atNotes(page);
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
    assert.deepEqual(await openedCalls(quiet[0][0]), [quiet[0][0]], "opening a note logs it once");
    await keys(page, "Escape");
    await page.waitForSelector("#main .qrow.selected");
  },

  async historyEmpty(theme) {
    fixtures();
    const page = await open(theme, { startup: FRESH });
    await atNotes(page);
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
    await atNotes(page);
    await keys(page, "g", "h");
    await page.waitForSelector("#main .year");
    assert.equal(await page.isVisible("#backfill"), false, "a folder that isn't a git repository has no history to read");
    await keys(page, "b");
    assert.ok(!(await calls()).some(([cmd]) => cmd === "history_backfill"));
  },

  async map(theme) {
    const page = await open(theme);
    await atNotes(page);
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
    const picked = await page.textContent("#main .mapstatus b");
    await keys(page, "0", "Enter");
    await titled(page, picked);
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
    await atNotes(page);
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
/** A point on the map over a dot: where the pointer turns to a hand, to click. The page draws a pointer's move a microtask later. */
const dotAt = (page) =>
  page.evaluate(async () => {
    const canvas = document.querySelector("#main .mapcanvas");
    const box = canvas.getBoundingClientRect();
    for (let y = box.top + 60; y < box.bottom - 60; y += 4)
      for (let x = box.left + 200; x < box.right - 20; x += 4) {
        if (document.elementFromPoint(x, y) !== canvas) continue;
        canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: y, bubbles: true }));
        await Promise.resolve();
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
// A full run peaked at 793 MB RSS on 2026-12-13. The page leak #540 fixed reached about 17 GB.
const PEAK_MB = 2000;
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
      try {
        const now = held();
        if (now.mb > peak.mb) peak = { ...now, at: `${name} ${theme}` };
      } finally {
        await Promise.all(browser.contexts().map((context) => context.close()));
      }
    }
  }
}
fixtures();
const atPeak = `${peak.mb} MB RSS in ${peak.processes} processes, at the end of ${peak.at}`;
if (peak.mb > PEAK_MB) {
  failed = true;
  console.log(`FAIL peak memory ${atPeak}, over ${PEAK_MB} MB`);
} else console.log(`peak memory ${atPeak}`);
if (problems.length) {
  failed = true;
  console.log(problems.join("\n"));
}
await browser.close();
finished = true;
server.kill();
process.exit(failed ? 1 : 0);
