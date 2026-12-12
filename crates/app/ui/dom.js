// Building the page. Text from notes only ever goes in as text: nothing here parses HTML.

const SVG = "http://www.w3.org/2000/svg";

/**
 * An element. `props`: `class`, `text`, `on<event>` handlers, `data` for the dataset, anything
 * else as an attribute (`true` as an empty one); null and false are left out. Children: nodes,
 * or anything else as text; arrays are flattened.
 */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props ?? {})) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "text") el.textContent = v;
    else if (k === "data") Object.assign(el.dataset, v);
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat(Infinity)) {
    if (kid != null && kid !== false) el.append(kid instanceof Node ? kid : String(kid));
  }
  return el;
}

export function icon(name, cls = "") {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("class", `icon ${cls}`);
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(SVG, "use");
  use.setAttribute("href", `#i-${name}`);
  svg.append(use);
  return svg;
}

export const kbd = (...keys) => keys.map((key) => h("kbd", { text: key }));
export const mono = (text) => h("span", { class: "mono", text });
export const plural = (n, one, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** Words as a sentence: a capital first, and a full stop unless one ends it. */
export const sentence = (words) => {
  const s = words.charAt(0).toUpperCase() + words.slice(1);
  return /[.!?]$/.test(s) ? s : `${s}.`;
};

/** A list as said in a sentence: `a`, `a or b`, `a, b or c`. */
export const either = (list) => (list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} or ${list.at(-1)}`);

const CAPS = { " ": "Space", Delete: "Del", Backspace: "⌫", ArrowUp: "↑", ArrowDown: "↓" };

/** A key as the keymap names it (`Shift+Delete`), as the keys to press together. */
export const combo = (key) => kbd(...key.split("+").map((part) => CAPS[part] ?? part));

/** Lowercase with accents and ʻokina taken out, as the engine's `search_key` folds what it searches. */
export const fold = (s) =>
  s
    .normalize("NFD")
    .replace(/[\u0300-\u036f\u02bb]/g, "")
    .toLowerCase();

export const viewHead = (title, sub, ...right) =>
  h("header", { class: "view-head" }, h("div", { class: "grow" }, h("h1", { text: title }), h("div", { class: "sub", text: sub })), right);

export const hints = (...pairs) =>
  h(
    "div",
    { class: "hints" },
    pairs.map(([keys, what]) => h("span", {}, kbd(...keys), what)),
  );

export const emptyState = (glyph, title, text, ...actions) =>
  h(
    "div",
    { class: "empty" },
    icon(glyph, "glyph"),
    h("h2", { text: title }),
    h("p", { text }),
    actions.length ? h("div", {}, actions) : null,
  );

/**
 * A notice at the foot of the window, with actions `{ label, run, key, glyph }`. A new `ok` one
 * replaces the last; a `warn` one stays until it is dismissed, unless given a `timeout`. Returns it.
 */
export function toast({ kind = "ok", glyph = "check", title, detail, actions = [], timeout = kind === "warn" ? 0 : 6000 }) {
  const box = document.getElementById("toasts");
  const t = h("div", { class: `toast ${kind}`, role: kind === "warn" ? "alert" : "status", data: { glyph } });
  const close = () => {
    t.classList.add("out");
    setTimeout(() => t.remove(), 200);
  };
  const act = (a) => {
    const run = () => {
      close();
      a.run();
    };
    return h(
      "button",
      { class: "btn ghost", type: "button", onclick: run },
      a.glyph ? icon(a.glyph, "sm") : null,
      a.label,
      a.key ? kbd(a.key) : null,
    );
  };
  t.append(
    icon(glyph),
    h("div", {}, h("div", { class: "t", text: title }), detail ? h("div", { class: "d" }, detail) : null),
    h(
      "div",
      { class: "acts" },
      actions.map(act),
      h("button", { class: "x", type: "button", "aria-label": "Dismiss", onclick: close }, icon("x", "sm")),
    ),
  );
  if (kind === "ok") box.querySelectorAll(".toast.ok").forEach((old) => old.remove());
  box.append(t);
  if (timeout) setTimeout(close, timeout);
  return t;
}

export const dismissWarnings = () => document.querySelectorAll(".toast.warn").forEach((t) => t.remove());

/**
 * Takes the notices of what was done off the screen: they speak of the view they were done in.
 * The last change can still be undone by its key; a warning stays until it is dismissed.
 */
export function dismissNotices() {
  for (const t of document.querySelectorAll(".toast.ok")) {
    t.classList.add("out");
    setTimeout(() => t.remove(), 200);
  }
}
