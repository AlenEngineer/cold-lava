<!--
  Map: every note a dot (the MAX_NOTES touched last, in a bigger mine) and every link between two
  notes a line, laid out by force.js and drawn on a canvas. A dot's colour says how recently the
  note was changed or opened (warm this week, greying over the year after), its size how many
  links it has. The layout, the view and the pick live in this module across mounts, so coming
  back to the map finds it as it was left. Drag pans, the wheel and + − 0 zoom, the arrow keys pick
  the nearest note that way, and Enter or a click opens the picked one.
-->
<script module>
  /** What outlives the view: the nodes and their layout, where the view looks, and the note picked. */
  const M = {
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
    sel: -1,
  };
</script>

<script>
  import { untrack } from "svelte";
  import { BANDS, ago, bandOf, lastTouch } from "../lib/activity.js";
  import { REST, simulation, tick } from "../lib/force.js";
  import { app, dialogOpen, openFirstRun, openNote } from "../lib/store.svelte.js";
  import { leftOut, plural, titleOf } from "../lib/format.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const MIN_ZOOM = 0.04;
  const MAX_ZOOM = 6;
  /** Names drawn at most, each where it covers no other. */
  const MAX_NAMES = 120;

  let wrap = $state(null);
  let canvas = $state(null);
  let legend = $state(null);
  let statusBar = $state(null);

  let hover = $state(-1);
  let sel = $state(M.sel);
  /** Notes in each band, as the legend counts them. */
  let counts = $state(BANDS.map(() => 0));
  let edgeCount = $state(M.edges.length);
  let panning = $state(false);
  /** Counts the rebuilds, so what reads the nodes reads them again. */
  let built = $state(0);

  let frame = 0;
  let colours = null;

  const n = $derived(app.graph?.list.length ?? 0);
  const sub = $derived.by(() => {
    if (!n) return "No notes";
    const total = app.graph.notes;
    const notes = n < total ? `${n.toLocaleString()} of ${plural(total, "note")}, the latest touched` : plural(n, "note");
    return `${notes}, ${plural(edgeCount, "link")}`;
  });
  const left = $derived(leftOut(app.summary));

  /** The status line's note: the one under the pointer, else the one picked. */
  const focused = $derived.by(() => {
    void built;
    const node = M.nodes[hover >= 0 ? hover : sel];
    if (!node) return null;
    return {
      band: node.band,
      title: node.title,
      folder: node.folder,
      touch: node.touch ? `${node.touch.how} ${ago(node.touch.days)}` : "no history yet",
      links: plural(node.degree, "link"),
    };
  });

  const pick = (i) => {
    M.sel = i;
    sel = i;
  };

  // ---------- the nodes ----------

  /** Nodes and edges from the notes read; a note already on the map keeps its place. */
  function build(graph, history) {
    const { list } = graph;
    const links = list.map((row) => graph.links[row.path] ?? []);
    const was = new Map(M.nodes.map((node) => [node.path, node]));
    const index = new Map(list.map((row, i) => [row.path, i]));
    const activity = new Map((history?.notes ?? []).map((note) => [note.path, note]));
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
    pick(selected ? (index.get(selected) ?? -1) : -1);
    hover = -1;
    counts = M.byBand.map((band) => band.length);
    edgeCount = edges.length;
    built += 1;
    const shape = `${list.map((row) => row.path).join("\n")}|${edges.join(" ")}`;
    if (shape !== M.shape) {
      M.shape = shape;
      M.sim = simulation(M.nodes, edges);
    }
  }

  /** The colours the canvas draws with, as style.css gives them for the theme on screen. */
  function readColours() {
    const root = getComputedStyle(document.documentElement);
    const token = (name) => root.getPropertyValue(name).trim();
    colours = {
      bands: [...legend.querySelectorAll(".band")].map((swatch) => getComputedStyle(swatch).backgroundColor),
      edge: token("--border-strong"),
      accent: token("--accent"),
      text: token("--text"),
      halo: token("--surface"),
      font: `11.5px ${token("--font")}`,
    };
  }

  // A new read of the notes, links or history rebuilds the nodes; the layout carries on from where it was.
  $effect(() => {
    const graph = app.graph && $state.snapshot(app.graph);
    const history = app.history && $state.snapshot(app.history);
    if (!graph?.list.length || !canvas || !legend) return;
    untrack(() => {
      build(graph, history);
      readColours();
      resize();
    });
  });

  // The canvas follows its box's size and the theme, and stops drawing once the view goes.
  $effect(() => {
    if (!wrap || !canvas) return;
    const box = new ResizeObserver(() => resize());
    box.observe(wrap);
    const theme = () => {
      readColours();
      schedule();
    };
    const attrs = new MutationObserver(theme);
    attrs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const dark = matchMedia("(prefers-color-scheme: dark)");
    dark.addEventListener("change", theme);
    // Wheel zoom must cancel the page's scroll, which a passive listener can't.
    canvas.addEventListener("wheel", wheel, { passive: false });
    const el = canvas;
    return () => {
      box.disconnect();
      attrs.disconnect();
      dark.removeEventListener("change", theme);
      el.removeEventListener("wheel", wheel);
      cancelAnimationFrame(frame);
      frame = 0;
      drag = null;
    };
  });

  // ---------- drawing ----------

  function resize() {
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    if (!w || !h) return;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    if (M.fitted) fit(false);
    schedule();
  }

  function schedule() {
    frame ||= requestAnimationFrame(animate);
  }

  function animate() {
    frame = 0;
    if (!canvas?.isConnected || !colours) return;
    let more = false;
    if (M.sim && M.sim.alpha > REST) {
      more = tick(M.sim);
      if (M.fitted) fit(false);
    }
    paint();
    if (more) schedule();
  }

  function paint() {
    const { view } = M;
    const C = colours;
    const ctx = canvas.getContext("2d");
    const dpr = window.devicePixelRatio || 1;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const { k } = view;
    const ox = w / 2 + view.x;
    const oy = h / 2 + view.y;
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

    const focus = hover >= 0 ? hover : M.sel;
    if (focus >= 0) {
      const f = nodes[focus];
      ctx.strokeStyle = C.accent;
      ctx.lineWidth = 1.6 / k;
      ctx.beginPath();
      for (const [a, b] of M.edges) {
        if (a !== focus && b !== focus) continue;
        const o = nodes[a === focus ? b : a];
        ctx.moveTo(f.x, f.y);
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

    for (const [i, width] of [
      [M.sel, 2],
      [hover, 1.5],
    ]) {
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
      if (x < -100 || y < -20 || x > w + 20 || y > h + 20) return false;
      const at = x + node.size * grow * k + 4;
      node.width ??= ctx.measureText(node.title).width;
      const over = (r) => at < r.x + r.w && at + node.width > r.x && Math.abs(y - r.y) < 14;
      if (!always && taken.some(over)) return false;
      taken.push({ x: at, y, w: node.width });
      ctx.strokeText(node.title, at, y);
      ctx.fillText(node.title, at, y);
      return true;
    };
    for (const i of [M.sel, hover]) if (i >= 0) named(nodes[i], true);
    let names = MAX_NAMES;
    for (const node of M.byLinks) if (names > 0 && named(node, false)) names -= 1;
  }

  // ---------- the pointer ----------

  /** The note under a point on the canvas, or -1. */
  function hit(sx, sy) {
    const { k } = M.view;
    const x = (sx - canvas.clientWidth / 2 - M.view.x) / k;
    const y = (sy - canvas.clientHeight / 2 - M.view.y) / k;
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
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.offsetX, y: e.offsetY, vx: M.view.x, vy: M.view.y, moved: false };
  }

  function moved(e) {
    if (!drag) return hovering(hit(e.offsetX, e.offsetY));
    const [dx, dy] = [e.offsetX - drag.x, e.offsetY - drag.y];
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    M.fitted = false;
    M.view.x = drag.vx + dx;
    M.view.y = drag.vy + dy;
    panning = true;
    schedule();
  }

  function up(e) {
    const was = drag;
    drag = null;
    panning = false;
    if (!was || was.moved) return;
    const i = hit(e.offsetX, e.offsetY);
    if (i < 0) return;
    pick(i);
    openNote(M.nodes[i].path);
  }

  function hovering(i) {
    if (i === hover) return;
    hover = i;
    schedule();
  }

  function wheel(e) {
    e.preventDefault();
    zoomAt(e.offsetX, e.offsetY, Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0015)));
  }

  // ---------- the view ----------

  function zoomAt(sx, sy, by) {
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    const { x, y, k } = M.view;
    const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, k * by));
    const wx = (sx - w / 2 - x) / k;
    const wy = (sy - h / 2 - y) / k;
    M.view = { x: sx - w / 2 - wx * next, y: sy - h / 2 - wy * next, k: next };
    M.fitted = false;
    schedule();
  }

  /** Zooms about the picked note when there is one, else about the middle. */
  function zoomBy(by) {
    if (!canvas) return;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    const node = M.nodes[M.sel];
    if (node) zoomAt(w / 2 + M.view.x + node.x * M.view.k, h / 2 + M.view.y + node.y * M.view.k, by);
    else zoomAt(w / 2, h / 2, by);
  }

  /**
   * The canvas's margins the legend and the status line cover: on a wide map the legend takes the
   * left; on a narrow one, the top. The right keeps room for names.
   */
  function clear() {
    const bottom = (statusBar?.offsetHeight ?? 0) + 28;
    const below = (legend?.offsetTop ?? 0) + (legend?.offsetHeight ?? 0) + 16;
    const beside = (legend?.offsetLeft ?? 0) + (legend?.offsetWidth ?? 0) + 16;
    return canvas.clientWidth < 720 ? { left: 24, top: below, bottom } : { left: beside, top: 56, bottom };
  }

  /** Shows every note; `asked`: the person asked, so the view keeps following the layout as it settles. */
  function fit(asked) {
    if (!M.nodes.length || !canvas) return;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const { x, y } of M.nodes) {
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x);
      y1 = Math.max(y1, y);
    }
    const { left: l, top, bottom } = clear();
    const right = 110;
    const [room, roomY] = [Math.max(80, w - l - right), Math.max(80, h - top - bottom)];
    const k = Math.min(MAX_ZOOM / 2, Math.max(MIN_ZOOM, Math.min(room / (x1 - x0 || 1), roomY / (y1 - y0 || 1))));
    M.view = { x: l + room / 2 - w / 2 - ((x0 + x1) / 2) * k, y: top + roomY / 2 - h / 2 - ((y0 + y1) / 2) * k, k };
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
    if (!nodes.length || !canvas) return;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    let best = -1;
    let bestScore = Infinity;
    if (M.sel < 0) {
      const cx = -M.view.x / M.view.k;
      const cy = -M.view.y / M.view.k;
      nodes.forEach((node, i) => {
        const d = Math.hypot(node.x - cx, node.y - cy);
        if (d < bestScore) [best, bestScore] = [i, d];
      });
    } else {
      const p = nodes[M.sel];
      nodes.forEach((node, i) => {
        if (i === M.sel) return;
        const [vx, vy] = [node.x - p.x, node.y - p.y];
        const dist = Math.hypot(vx, vy);
        if (vx * dx + vy * dy <= 0.5 * dist) return;
        const score = dist + 2 * Math.abs(vx * dy - vy * dx);
        if (score < bestScore) [best, bestScore] = [i, score];
      });
    }
    if (best < 0) return;
    pick(best);
    const node = nodes[best];
    const sx = w / 2 + M.view.x + node.x * M.view.k;
    const sy = h / 2 + M.view.y + node.y * M.view.k;
    if (sx < 40 || sy < 40 || sx > w - 40 || sy > h - 40) {
      M.view.x -= sx - w / 2;
      M.view.y -= sy - h / 2;
      M.fitted = false;
    }
    schedule();
  }

  // ---------- the keys ----------

  const KEYS = {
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

  /** A key the window's own keymap doesn't take: not while typing or on a button, nor with a dialog or the key list open. */
  function onkeydown(e) {
    const run = KEYS[e.key];
    if (!run || !n || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
    if (dialogOpen() || app.keysOpen || app.firstRun) return;
    if (e.target instanceof Element && e.target.closest("input, textarea, select, button, a, [contenteditable]")) return;
    e.preventDefault();
    run();
  }
</script>

<svelte:window {onkeydown} />

<header class="view-head">
  <div class="grow">
    <h1>Map</h1>
    <div class="sub">{sub}</div>
  </div>
  <div class="hints">
    <span><Kbd keys={["←", "→", "↑", "↓"]} />pick</span>
    <span><Kbd keys="Enter" />open</span>
    <span><Kbd keys={["+", "−"]} />zoom</span>
    <span><Kbd keys="0" />fit</span>
  </div>
</header>

{#if !app.summary?.notes || !n}
  <div class="scroll">
    <div class="empty">
      <Icon name="inbox" size="glyph" />
      <h2>No notes in this folder yet</h2>
      <p>
        lode reads every .md file in {app.ws?.root} and its subfolders, but not hidden folders or a folder with its own .lode.toml or .obsidian/.{left
          ? ` Here, ${left}.`
          : ""} Write a note in your editor and it shows up here at once.
      </p>
      <div>
        <button class="btn" type="button" onclick={() => openFirstRun({ path: app.ws?.root ?? "" })}><Icon name="folder" size="sm" />Choose another folder</button>
      </div>
    </div>
  </div>
{:else}
  <div class="map" bind:this={wrap}>
    <!-- The map is a picture to assistive tech, its label saying what it shows; the keys work from the window. -->
    <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role -->
    <canvas
      bind:this={canvas}
      class="mapcanvas"
      class:over={hover >= 0}
      class:panning
      role="img"
      tabindex="-1"
      aria-label="Map of {sub}, coloured by when each was last changed or opened"
      onpointerdown={down}
      onpointermove={moved}
      onpointerup={up}
      onpointercancel={() => ((drag = null), (panning = false))}
      onpointerleave={() => hovering(-1)}
    ></canvas>
    <div class="maplegend" bind:this={legend} aria-label="What the colours mean">
      <div class="lh">Last changed or opened</div>
      {#each BANDS as band, i (band.name)}
        <div class="li"><i class="band b{i}"></i><span>{band.name}</span><b>{counts[i]}</b></div>
      {/each}
      <div class="lf"><i class="dot-s"></i><i class="dot-l"></i>More links, bigger dot</div>
    </div>
    <div class="mapzoom">
      <button class="btn" type="button" title="Zoom in (+)" aria-label="Zoom in (+)" onclick={() => zoomBy(1.3)}>+</button>
      <button class="btn" type="button" title="Zoom out (−)" aria-label="Zoom out (−)" onclick={() => zoomBy(1 / 1.3)}>−</button>
      <button class="btn" type="button" title="Show every note (0)" aria-label="Show every note (0)" onclick={() => fit(true)}>Fit</button>
    </div>
    <div class="mapstatus" role="status" bind:this={statusBar}>
      {#if focused}
        <i class="band b{focused.band}"></i>
        <b>{focused.title}</b>
        {#if focused.folder}<span class="mono folder">{focused.folder}/</span>{/if}
        <span>{focused.touch}</span>
        <span>{focused.links}</span>
        <span class="open"><Icon name="fwd" size="sm" />Enter or click opens it</span>
      {:else}
        <span class="muted">Point at a dot to see its note, or press an arrow key to pick one. Drag to move, scroll to zoom.</span>
      {/if}
    </div>
  </div>
{/if}
