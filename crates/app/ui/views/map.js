// Map: every note a dot (the 2,000 touched last, in a bigger workspace) and every link between two
// notes a line, laid out by force.js and drawn on a canvas. A dot's colour says how recently the
// note was changed or opened (warm this week, greying over the year after), its size how many
// links it has. The layout, the view and the pick live here across redraws, so coming back to the
// map finds it as it was left.

import { BANDS, ago, bandOf, lastTouch } from "../activity.js";
import * as api from "../api.js";
import { S, emptyWorkspace, openNote } from "../app.js";
import { h, hints, icon, plural, viewHead } from "../dom.js";
import { REST, simulation, tick } from "../force.js";
import { titleOf } from "../items.js";

const MIN_ZOOM = 0.04;
const MAX_ZOOM = 6;
/** Names drawn at most, each where it covers no other. */
const MAX_NAMES = 120;
/**
 * Notes drawn at most: those last changed or opened most recently. Past a couple of thousand the
 * layout and the drawing fall far behind the screen, and a map of every note is a tangle.
 */
const MAX_NOTES = 2000;

export async function load() {
  const [list, history, links] = await Promise.all([api.notes(), api.history(), api.links()]);
  S.history = history;
  S.graph = { list: latest(list, history), notes: list.length, links };
}

/** The MAX_NOTES notes of `list` touched last, in the list's order. */
function latest(list, history) {
  if (list.length <= MAX_NOTES) return list;
  const at = new Map(history.notes.map((note) => [note.path, new Date(lastTouch(note).at).getTime()]));
  const when = (row) => at.get(row.path) ?? -Infinity;
  const kept = new Set([...list].sort((a, b) => when(b) - when(a)).slice(0, MAX_NOTES).map((row) => row.path));
  return list.filter((row) => kept.has(row.path));
}

const M = {
  wrap: null,
  canvas: null,
  status: null,
  legend: null,
  nodes: [],
  byBand: [],
  /** Whose names go on first, where there is room: the notes with most links. */
  byLinks: [],
  edges: [],
  shape: "",
  sim: null,
  view: { x: 0, y: 0, k: 1 },
  /** The view follows the layout as it settles, until the person moves it. */
  fitted: true,
  hover: -1,
  sel: -1,
  frame: 0,
  colours: null,
};

export const keys = {
  ArrowLeft: () => step(-1, 0),
  ArrowRight: () => step(1, 0),
  ArrowUp: () => step(0, -1),
  ArrowDown: () => step(0, 1),
  Enter: () => M.sel >= 0 && openNote(M.nodes[M.sel].path),
  "+": () => zoomBy(1.3),
  "=": () => zoomBy(1.3),
  "-": () => zoomBy(1 / 1.3),
  0: () => fit(true),
};

export function draw(main) {
  const n = S.graph?.list.length ?? 0;
  const keys = hints([["←", "→", "↑", "↓"], "pick"], [["Enter"], "open"], [["+", "−"], "zoom"], [["0"], "fit"]);
  if (!S.summary.notes || !n) return main.append(viewHead("Map", "No notes", keys), h("div", { class: "scroll" }, emptyWorkspace()));
  M.wrap ??= scaffold();
  build();
  const notes = n < S.graph.notes ? `${n.toLocaleString()} of ${plural(S.graph.notes, "note")}, the latest touched` : plural(n, "note");
  const sub = `${notes}, ${plural(M.edges.length, "link")}`;
  M.canvas.setAttribute("aria-label", `Map of ${sub}, coloured by when each was last changed or opened`);
  main.append(viewHead("Map", sub, keys), M.wrap);
  M.colours = colours();
  resize();
  say();
  schedule();
}

function scaffold() {
  const canvas = h("canvas", { class: "mapcanvas", role: "img", tabindex: "-1" });
  const button = (glyph, label, run) => h("button", { class: "btn", type: "button", title: label, "aria-label": label, onclick: run }, glyph);
  const zoom = h("div", { class: "mapzoom" }, button("+", "Zoom in (+)", () => zoomBy(1.3)), button("−", "Zoom out (−)", () => zoomBy(1 / 1.3)), button("Fit", "Show every note (0)", () => fit(true)));
  M.canvas = canvas;
  M.legend = h("div", { class: "maplegend", "aria-label": "What the colours mean" });
  M.status = h("div", { class: "mapstatus", role: "status" });
  const wrap = h("div", { class: "map" }, canvas, M.legend, zoom, M.status);
  canvas.addEventListener("pointerdown", down);
  canvas.addEventListener("pointermove", moved);
  canvas.addEventListener("pointerup", up);
  canvas.addEventListener("pointerleave", () => hover(-1));
  canvas.addEventListener("wheel", wheel, { passive: false });
  new ResizeObserver(resize).observe(wrap);
  return wrap;
}

/** Nodes and edges from the notes read; a note already on the map keeps its place. */
function build() {
  const { list } = S.graph;
  const links = list.map((row) => S.graph.links[row.path] ?? []);
  const was = new Map(M.nodes.map((node) => [node.path, node]));
  const index = new Map(list.map((row, i) => [row.path, i]));
  const activity = new Map((S.history?.notes ?? []).map((note) => [note.path, note]));
  const seen = new Set();
  const edges = [];
  links.forEach((targets, a) => {
    for (const path of targets) {
      const b = index.get(path);
      if (b == null || b === a) continue;
      const key = a < b ? `${a} ${b}` : `${b} ${a}`;
      if (seen.has(key)) continue;
      seen.add(key);
      edges.push([a, b]);
    }
  });
  const degree = new Array(list.length).fill(0);
  for (const [a, b] of edges) {
    degree[a] += 1;
    degree[b] += 1;
  }
  const selected = M.nodes[M.sel]?.path;
  M.nodes = list.map((row, i) => {
    const node = was.get(row.path) ?? { path: row.path, x: null, y: null };
    const note = activity.get(row.path);
    node.title = row.title ?? titleOf(row.path);
    node.width = undefined;
    node.folder = row.folder ?? "";
    node.touch = note ? lastTouch(note) : null;
    node.band = node.touch ? bandOf(node.touch.days) : BANDS.length - 1;
    node.degree = degree[i];
    node.size = 2.6 + 1.5 * Math.sqrt(degree[i]);
    return node;
  });
  M.byBand = BANDS.map((_, band) => M.nodes.filter((node) => node.band === band));
  M.byLinks = [...M.nodes].sort((a, b) => b.degree - a.degree);
  M.edges = edges;
  M.sel = selected ? (index.get(selected) ?? -1) : -1;
  M.hover = -1;
  const shape = `${list.map((row) => row.path).join("\n")}|${edges.join(" ")}`;
  if (shape !== M.shape) {
    M.shape = shape;
    M.sim = simulation(M.nodes, edges);
  }
  legend();
}

function legend() {
  M.legend.replaceChildren(
    h("div", { class: "lh", text: "Last changed or opened" }),
    ...BANDS.map((band, i) => h("div", { class: "li" }, h("i", { class: `band b${i}` }), h("span", { text: band.name }), h("b", { text: M.byBand[i].length }))),
    h("div", { class: "lf" }, h("i", { class: "dot-s" }), h("i", { class: "dot-l" }), "More links, bigger dot"),
  );
}

/** The colours the canvas draws with, as style.css gives them for the theme on screen. */
function colours() {
  const root = getComputedStyle(document.documentElement);
  const token = (name) => root.getPropertyValue(name).trim();
  return {
    bands: [...M.legend.querySelectorAll(".band")].map((swatch) => getComputedStyle(swatch).backgroundColor),
    edge: token("--border-strong"),
    accent: token("--accent"),
    text: token("--text"),
    halo: token("--surface"),
    font: `11.5px ${token("--font")}`,
  };
}

function resize() {
  const { canvas } = M;
  const dpr = window.devicePixelRatio || 1;
  const [w, hgt] = [canvas.clientWidth, canvas.clientHeight];
  if (!w || !hgt) return;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(hgt * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(hgt * dpr);
  }
  if (M.fitted) fit(false);
  schedule();
}

const schedule = () => {
  M.frame ||= requestAnimationFrame(animate);
};

function animate() {
  M.frame = 0;
  if (!M.wrap?.isConnected) return;
  let more = false;
  if (M.sim && M.sim.alpha > REST) {
    more = tick(M.sim);
    if (M.fitted) fit(false);
  }
  paint();
  if (more) schedule();
}

function paint() {
  const { canvas, view, colours: C } = M;
  const ctx = canvas.getContext("2d");
  const dpr = window.devicePixelRatio || 1;
  const [w, hgt] = [canvas.clientWidth, canvas.clientHeight];
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, hgt);
  const { k } = view;
  const ox = w / 2 + view.x;
  const oy = hgt / 2 + view.y;
  ctx.setTransform(dpr * k, 0, 0, dpr * k, dpr * ox, dpr * oy);
  const nodes = M.nodes;
  const grow = 1 / Math.sqrt(k);

  ctx.lineWidth = 1 / k;
  ctx.strokeStyle = C.edge;
  ctx.globalAlpha = 0.75;
  ctx.beginPath();
  for (const [a, b] of M.edges) {
    ctx.moveTo(nodes[a].x, nodes[a].y);
    ctx.lineTo(nodes[b].x, nodes[b].y);
  }
  ctx.stroke();
  ctx.globalAlpha = 1;

  const focus = M.hover >= 0 ? M.hover : M.sel;
  if (focus >= 0) {
    const f = nodes[focus];
    ctx.strokeStyle = C.accent;
    ctx.lineWidth = 1.6 / k;
    ctx.beginPath();
    for (const [a, b] of M.edges) {
      if (a !== focus && b !== focus) continue;
      ctx.moveTo(f.x, f.y);
      const o = nodes[a === focus ? b : a];
      ctx.lineTo(o.x, o.y);
    }
    ctx.stroke();
  }

  M.byBand.forEach((band, i) => {
    ctx.fillStyle = C.bands[i];
    ctx.beginPath();
    for (const node of band) {
      const r = node.size * grow;
      ctx.moveTo(node.x + r, node.y);
      ctx.arc(node.x, node.y, r, 0, Math.PI * 2);
    }
    ctx.fill();
  });

  for (const [i, width] of [[M.sel, 2], [M.hover, 1.5]]) {
    if (i < 0) continue;
    const node = nodes[i];
    ctx.strokeStyle = C.accent;
    ctx.lineWidth = width / k;
    ctx.beginPath();
    ctx.arc(node.x, node.y, node.size * grow + 3 / k, 0, Math.PI * 2);
    ctx.stroke();
  }

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.font = C.font;
  ctx.textBaseline = "middle";
  ctx.lineJoin = "round";
  ctx.lineWidth = 3;
  ctx.strokeStyle = C.halo;
  ctx.fillStyle = C.text;
  const taken = [];
  const named = (node, always) => {
    const x = ox + node.x * k;
    const y = oy + node.y * k;
    if (x < -100 || y < -20 || x > w + 20 || y > hgt + 20) return false;
    const at = x + node.size * grow * k + 4;
    node.width ??= ctx.measureText(node.title).width;
    const over = (r) => at < r.x + r.w && at + node.width > r.x && Math.abs(y - r.y) < 14;
    if (!always && taken.some(over)) return false;
    taken.push({ x: at, y, w: node.width });
    ctx.strokeText(node.title, at, y);
    ctx.fillText(node.title, at, y);
    return true;
  };
  for (const i of [M.sel, M.hover]) if (i >= 0) named(nodes[i], true);
  let left = MAX_NAMES;
  for (const node of M.byLinks) if (left > 0 && named(node, false)) left -= 1;
}

/** The note under a point on the canvas, or -1. */
function hit(sx, sy) {
  const { k } = M.view;
  const [w, hgt] = [M.canvas.clientWidth, M.canvas.clientHeight];
  const x = (sx - w / 2 - M.view.x) / k;
  const y = (sy - hgt / 2 - M.view.y) / k;
  const grow = 1 / Math.sqrt(k);
  let best = -1;
  let bestD = Infinity;
  M.nodes.forEach((node, i) => {
    const d = Math.hypot(node.x - x, node.y - y);
    if (d < node.size * grow + 5 / k && d < bestD) [best, bestD] = [i, d];
  });
  return best;
}

let drag = null;

function down(e) {
  if (e.button !== 0) return;
  M.canvas.setPointerCapture(e.pointerId);
  drag = { x: e.offsetX, y: e.offsetY, vx: M.view.x, vy: M.view.y, moved: false };
}

function moved(e) {
  if (!drag) return hover(hit(e.offsetX, e.offsetY));
  const [dx, dy] = [e.offsetX - drag.x, e.offsetY - drag.y];
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true;
  M.fitted = false;
  M.view.x = drag.vx + dx;
  M.view.y = drag.vy + dy;
  M.canvas.classList.add("panning");
  schedule();
}

function up(e) {
  const was = drag;
  drag = null;
  M.canvas.classList.remove("panning");
  if (!was || was.moved) return;
  const i = hit(e.offsetX, e.offsetY);
  if (i < 0) return;
  M.sel = i;
  openNote(M.nodes[i].path);
}

function hover(i) {
  if (i === M.hover) return;
  M.hover = i;
  M.canvas.classList.toggle("over", i >= 0);
  say();
  schedule();
}

function wheel(e) {
  e.preventDefault();
  zoomAt(e.offsetX, e.offsetY, Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0015)));
}

function zoomAt(sx, sy, by) {
  const [w, hgt] = [M.canvas.clientWidth, M.canvas.clientHeight];
  const { x, y, k } = M.view;
  const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, k * by));
  const wx = (sx - w / 2 - x) / k;
  const wy = (sy - hgt / 2 - y) / k;
  M.view = { x: sx - w / 2 - wx * next, y: sy - hgt / 2 - wy * next, k: next };
  M.fitted = false;
  schedule();
}

/** Zooms about the picked note when there is one in sight, else about the middle. */
function zoomBy(by) {
  const [w, hgt] = [M.canvas.clientWidth, M.canvas.clientHeight];
  const node = M.nodes[M.sel];
  if (node) zoomAt(w / 2 + M.view.x + node.x * M.view.k, hgt / 2 + M.view.y + node.y * M.view.k, by);
  else zoomAt(w / 2, hgt / 2, by);
}

/**
 * The canvas's margins the legend and the status line cover: on a wide map the legend takes the
 * left; on a narrow one, the top. The right keeps room for names.
 */
function clear() {
  const bottom = M.status.offsetHeight + 28;
  const below = M.legend.offsetTop + M.legend.offsetHeight + 16;
  const beside = M.legend.offsetLeft + M.legend.offsetWidth + 16;
  return M.canvas.clientWidth < 720 ? { left: 24, top: below, bottom } : { left: beside, top: 56, bottom };
}

/** Shows every note; `asked`: the person asked, so the view keeps following the layout as it settles. */
function fit(asked) {
  if (!M.nodes.length) return;
  const [w, hgt] = [M.canvas.clientWidth, M.canvas.clientHeight];
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const { x, y } of M.nodes) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  const { left, top, bottom } = clear();
  const right = 110;
  const [room, roomY] = [Math.max(80, w - left - right), Math.max(80, hgt - top - bottom)];
  const k = Math.min(MAX_ZOOM / 2, Math.max(MIN_ZOOM, Math.min(room / (x1 - x0 || 1), roomY / (y1 - y0 || 1))));
  M.view = { x: left + room / 2 - w / 2 - ((x0 + x1) / 2) * k, y: top + roomY / 2 - hgt / 2 - ((y0 + y1) / 2) * k, k };
  if (asked) {
    M.fitted = true;
    schedule();
  }
}

/**
 * Picks the note nearest in the direction of an arrow key: ahead of the picked one within 60° of
 * the arrow, the side distance counting double. With none picked, the one nearest the middle.
 */
function step(dx, dy) {
  const nodes = M.nodes;
  if (!nodes.length) return;
  const [w, hgt] = [M.canvas.clientWidth, M.canvas.clientHeight];
  let best = -1;
  let bestScore = Infinity;
  if (M.sel < 0) {
    const cx = (-M.view.x) / M.view.k;
    const cy = (-M.view.y) / M.view.k;
    nodes.forEach((node, i) => {
      const d = Math.hypot(node.x - cx, node.y - cy);
      if (d < bestScore) [best, bestScore] = [i, d];
    });
  } else {
    const p = nodes[M.sel];
    nodes.forEach((node, i) => {
      if (i === M.sel) return;
      const [vx, vy] = [node.x - p.x, node.y - p.y];
      const ahead = vx * dx + vy * dy;
      const dist = Math.hypot(vx, vy);
      if (ahead <= 0.5 * dist) return;
      const score = dist + 2 * Math.abs(vx * dy - vy * dx);
      if (score < bestScore) [best, bestScore] = [i, score];
    });
  }
  if (best < 0) return;
  M.sel = best;
  const node = nodes[best];
  const sx = w / 2 + M.view.x + node.x * M.view.k;
  const sy = hgt / 2 + M.view.y + node.y * M.view.k;
  if (sx < 40 || sy < 40 || sx > w - 40 || sy > hgt - 40) {
    M.view.x -= sx - w / 2;
    M.view.y -= sy - hgt / 2;
    M.fitted = false;
  }
  say();
  schedule();
}

/** The status line: the note under the pointer, else the one picked, else how to use the map. */
function say() {
  const node = M.nodes[M.hover >= 0 ? M.hover : M.sel];
  if (!node) {
    M.status.replaceChildren(h("span", { class: "muted", text: "Point at a dot to see its note, or press an arrow key to pick one. Drag to move, scroll to zoom." }));
    return;
  }
  const touch = node.touch ? `${node.touch.how} ${ago(node.touch.days)}` : "no history yet";
  M.status.replaceChildren(
    h("i", { class: `band b${node.band}` }),
    h("b", { text: node.title }),
    node.folder ? h("span", { class: "mono folder", text: `${node.folder}/` }) : null,
    h("span", { text: touch }),
    h("span", { text: plural(node.degree, "link") }),
    h("span", { class: "open" }, icon("fwd", "sm"), "Enter or click opens it"),
  );
}
