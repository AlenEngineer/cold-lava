// A force layout, after d3-force: each link pulls its two notes toward a set length, every note
// pushes the others away, and a weak pull toward the middle keeps unlinked notes in sight. Each
// tick moves the notes a step, less as `alpha` cools toward rest.

const LINK_LENGTH = 34;
const CHARGE = -38;
const GRAVITY = 0.07;
const DECAY = 0.42;
/** Past this distance two notes stop pushing each other: far ones change little but cost the most. */
const REACH2 = 380 * 380;
const COOLING = 1 - Math.pow(0.001, 1 / 320);
export const REST = 0.004;

/**
 * Where each note goes. `nodes` keep their `x`, `y` if they have one (a note seen before stays
 * put); new ones start on a spiral, in the order given. `edges`: pairs of node indices.
 */
export function simulation(nodes, edges) {
  const degree = new Float64Array(nodes.length);
  for (const [a, b] of edges) {
    degree[a] += 1;
    degree[b] += 1;
  }
  const links = edges.map(([a, b]) => ({ a, b, strength: 1 / Math.min(degree[a], degree[b]), bias: degree[a] / (degree[a] + degree[b]) }));
  const placed = nodes.filter((n) => n.x != null).length;
  nodes.forEach((n, i) => {
    n.vx = 0;
    n.vy = 0;
    if (n.x != null) return;
    const r = 9 * Math.sqrt(0.5 + i);
    const angle = i * Math.PI * (3 - Math.sqrt(5));
    n.x = r * Math.cos(angle);
    n.y = r * Math.sin(angle);
  });
  return { nodes, links, alpha: placed === nodes.length ? 0.3 : 1 };
}

export function tick(sim) {
  const { nodes, links } = sim;
  const alpha = sim.alpha;
  for (const { a, b, strength, bias } of links) {
    const s = nodes[a];
    const t = nodes[b];
    let dx = t.x + t.vx - s.x - s.vx || 1e-6;
    let dy = t.y + t.vy - s.y - s.vy || 1e-6;
    const l = Math.sqrt(dx * dx + dy * dy);
    const k = ((l - LINK_LENGTH) / l) * alpha * strength;
    dx *= k;
    dy *= k;
    t.vx -= dx * bias;
    t.vy -= dy * bias;
    s.vx += dx * (1 - bias);
    s.vy += dy * (1 - bias);
  }
  const tree = quadtree(nodes);
  for (const p of nodes) push(tree, p, alpha);
  for (const p of nodes) {
    p.vx = (p.vx - p.x * GRAVITY * alpha) * (1 - DECAY);
    p.vy = (p.vy - p.y * GRAVITY * alpha) * (1 - DECAY);
    p.x += p.vx;
    p.y += p.vy;
  }
  sim.alpha += (0 - sim.alpha) * COOLING;
  return sim.alpha > REST;
}

/**
 * Barnes–Hut: the notes in a square far enough away push as one, from their middle, so a tick
 * costs n log n rather than n². A square counts as far when its side is under THETA times the
 * distance to it.
 */
const THETA2 = 0.81;
/** Notes at the same spot share a square instead of splitting it forever. */
const DEEPEST = 32;

const square = (x, y, size) => ({ x, y, size, kids: null, notes: [], n: 0, cx: 0, cy: 0 });

function quadtree(nodes) {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const { x, y } of nodes) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  const root = square(x0, y0, Math.max(x1 - x0, y1 - y0) + 1);
  for (const p of nodes) insert(root, p, 0);
  weigh(root);
  return root;
}

function insert(sq, p, depth) {
  if (!sq.kids) {
    if (!sq.notes.length || depth >= DEEPEST) return void sq.notes.push(p);
    const [q] = sq.notes;
    sq.notes = [];
    sq.kids = [null, null, null, null];
    into(sq, q, depth);
  }
  into(sq, p, depth);
}

function into(sq, p, depth) {
  const half = sq.size / 2;
  const i = (p.x >= sq.x + half ? 1 : 0) + (p.y >= sq.y + half ? 2 : 0);
  sq.kids[i] ??= square(sq.x + (i & 1) * half, sq.y + (i >> 1) * half, half);
  insert(sq.kids[i], p, depth + 1);
}

function weigh(sq) {
  let n = 0;
  let sx = 0;
  let sy = 0;
  for (const p of sq.notes) {
    n += 1;
    sx += p.x;
    sy += p.y;
  }
  for (const kid of sq.kids ?? []) {
    if (!kid) continue;
    weigh(kid);
    n += kid.n;
    sx += kid.cx * kid.n;
    sy += kid.cy * kid.n;
  }
  sq.n = n;
  sq.cx = sx / n;
  sq.cy = sy / n;
}

function push(sq, p, alpha) {
  const dx = sq.cx - p.x;
  const dy = sq.cy - p.y;
  const l2 = dx * dx + dy * dy;
  if (sq.kids && sq.size * sq.size >= THETA2 * l2) {
    for (const kid of sq.kids) if (kid) push(kid, p, alpha);
    return;
  }
  if (sq.kids) return pushFrom(p, dx, dy, sq.n * alpha);
  for (const q of sq.notes) if (q !== p) pushFrom(p, q.x - p.x, q.y - p.y, alpha);
}

function pushFrom(p, dx, dy, weight) {
  let l2 = dx * dx + dy * dy;
  if (l2 > REACH2) return;
  if (l2 < 1) l2 = 1;
  const w = (CHARGE * weight) / l2;
  p.vx += dx * w;
  p.vy += dy * w;
}
