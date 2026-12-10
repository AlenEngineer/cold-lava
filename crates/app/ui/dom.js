// Building the page. Text from notes only ever goes in as text nodes: nothing here parses HTML.

/**
 * An element. `attrs`: `class`, `on<event>` handlers, booleans as properties (`checked`) or
 * empty attributes (`data-nav`), anything else as an attribute. Children: nodes, strings and
 * numbers (as text), arrays of them; null and false are skipped.
 */
export function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs ?? {})) {
    if (value == null || value === false) continue;
    if (name.startsWith("on")) el.addEventListener(name.slice(2), value);
    else if (name === "class") el.className = value;
    else if (value === true) name in el ? (el[name] = true) : el.setAttribute(name, "");
    else el.setAttribute(name, value);
  }
  el.append(...kept(children));
  return el;
}

/** Replaces what `el` holds, with children as `h` takes them. */
export function fill(el, ...children) {
  el.replaceChildren(...kept(children));
}

const kept = (children) => children.flat(Infinity).filter((child) => child != null && child !== false);

// Code spans, wikilinks, Markdown links and tags in an item's text, so they can be shown as such.
const SPANS = /(`+)(.+?)\1|!?\[\[(.+?)\]\]|!?\[([^\]]*)\]\(([^)\s]*)\)|#([\p{L}\p{N}_/-]+)/gu;

/**
 * An item's text as nodes: code as code, links as links that call `follow(target)`, and the
 * item's own `tags` as links to their query. A `#word` the engine didn't read as a tag stays text.
 */
export function rich(text, { tags = [], follow }) {
  const out = [];
  let at = 0;
  for (const m of text.matchAll(SPANS)) {
    const [whole, , code, wiki, label, href, tag] = m;
    if (tag !== undefined && !tags.includes(tag)) continue;
    out.push(text.slice(at, m.index));
    at = m.index + whole.length;
    if (code !== undefined) out.push(h("code", {}, code));
    else if (wiki !== undefined) out.push(wikilink(wiki, follow));
    else if (href !== undefined) out.push(link(label || href, decode(href.split("#")[0]), follow));
    else out.push(h("a", { class: "tag", href: `#/query?tag=${encodeURIComponent(tag)}` }, `#${tag}`));
  }
  out.push(text.slice(at));
  return out;
}

/** An item's text as it reads: what `rich` shows, as words only. */
export const plain = (text) =>
  rich(text, { follow() {} })
    .map((part) => (typeof part === "string" ? part : part.textContent))
    .join("");

function wikilink(inside, follow) {
  const [ref, display] = inside.split(/\\?\|/);
  const [target, sub] = ref.split("#");
  return link(display ?? (sub ? `${target} › ${sub}` : target), target, follow);
}

function link(label, target, follow) {
  const go = (e) => {
    e.preventDefault();
    follow(target);
  };
  return h("a", { class: "wikilink", href: "#", onclick: go }, label);
}

function decode(s) {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

let timer = 0;
let offered = null;

/** A notice at the foot of the window, with at most one action: `{ label, run, key }`. */
export function toast(message, action) {
  const shelf = document.getElementById("toast");
  offered = action ?? null;
  const button = action && h("button", { type: "button", onclick: takeAction }, action.label);
  fill(shelf, h("span", {}, message), button);
  shelf.classList.add("shown");
  clearTimeout(timer);
  timer = setTimeout(dismiss, action ? 8000 : 5000);
}

export function dismiss() {
  document.getElementById("toast").classList.remove("shown");
  offered = null;
}

/** Runs the notice's action, when it has one bound to `key` (or any, without a key). */
export function takeAction(key) {
  const action = offered;
  if (!action || (typeof key === "string" && action.key !== key)) return false;
  dismiss();
  action.run();
  return true;
}
