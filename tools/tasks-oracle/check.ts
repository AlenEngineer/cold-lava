// Reads every line of the corpus with the Tasks plugin and with lode, and every repeat rule with
// both, and prints where they differ. Exits 1 on a divergence `allowlist.json` doesn't explain,
// or on an allowlist entry that explains nothing.
//
//   bun tools/tasks-oracle/check.ts [--show N] [--dump FILE]
import { spawnSync, spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const HERE = dirname(new URL(import.meta.url).pathname);
const REPO = resolve(HERE, '../..');
const args = process.argv.slice(2);
const flag = (name: string) => {
    const at = args.indexOf(name);
    return at >= 0 ? args[at + 1] : undefined;
};
const SHOW = Number(flag('--show') ?? 3);

function run(cmd: string, argv: string[], opts: { cwd?: string; env?: Record<string, string> } = {}) {
    const r = spawnSync(cmd, argv, {
        cwd: opts.cwd,
        env: { ...process.env, ...opts.env },
        encoding: 'utf8',
        maxBuffer: 1 << 30,
    });
    if (r.status !== 0) {
        process.stderr.write(r.stderr ?? '');
        throw new Error(`${cmd} ${argv.join(' ')} exited with ${r.status}`);
    }
    return r.stdout;
}

const tasksDir = run('bash', [join(HERE, 'fetch.sh')]).trim();
const work = join(dirname(tasksDir), 'run');
mkdirSync(join(work, 'ws'), { recursive: true });

run('cargo', ['build', '-q', '-p', 'lode'], { cwd: REPO });
const lodeBin = join(process.env.CARGO_TARGET_DIR ?? join(REPO, 'target'), 'debug', 'lode');

// ---------------------------------------------------------------------------------------------
// The corpus.

const TASK_LINE = /^[ \t]*(?:[-*+]|[0-9]+[.)]) +\[.\].*$/;

function files(dir: string, ext: RegExp): string[] {
    const out: string[] = [];
    for (const name of readdirSync(dir)) {
        if (name === 'node_modules' || name.startsWith('.')) continue;
        const path = join(dir, name);
        if (statSync(path).isDirectory()) out.push(...files(path, ext));
        else if (ext.test(name)) out.push(path);
    }
    return out;
}

/** Task lines quoted in Tasks' tests and docs, and in lode's example workspace. */
function quoted(dirs: string[], ext: RegExp, fromStrings: boolean): string[] {
    const out: string[] = [];
    for (const dir of dirs) {
        for (const path of files(dir, ext)) {
            for (const raw of readFileSync(path, 'utf8').split('\n')) {
                let line = raw.replace(/\r$/, '');
                if (fromStrings) {
                    const m = line.match(/['"`]((?:[-*+]|[0-9]+[.)]) +\[.\][^'"`]*)['"`]/);
                    if (!m) continue;
                    line = m[1];
                }
                line = line.replace(/^[ \t>]*/, '');
                if (!TASK_LINE.test(line) || line.includes('${') || line.includes('\\n')) continue;
                out.push(line);
            }
        }
    }
    return out;
}

/** A seeded generator, so a rerun reads the same lines. */
function rng(seed: number) {
    let s = seed >>> 0;
    const next = () => {
        s = (s + 0x6d2b79f5) >>> 0;
        let t = s;
        t = Math.imul(t ^ (t >>> 15), t | 1);
        t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(next() * xs.length)];
    return { next, pick };
}

const RULES = [
    'every day',
    'every 3 days',
    'every weekday',
    'every week',
    'every 2 weeks',
    'every week on Monday',
    'every week on Tuesday, Friday',
    'every Sunday',
    'every month',
    'every 2 months',
    'every month on the 31st',
    'every month on the last Friday',
    'every month on the last',
    'every 6 months on the 2nd Wednesday',
    'every January on the 15th',
    'every year',
    'every 2 years',
    'every day when done',
    'every week when done',
    'every month on the 1st, 15th',
    'every quarter',
    'every fortnight',
    'every weekend',
    'every 3 weeks on Monday, Wednesday',
    'every month on the 2nd last Monday',
    'every year on March 1',
    'every February and August on the 29th',
    'every week until 2027-01-01',
    'every week for 3 times',
    'every hour',
    'every blah',
    'Every Week',
    'every week!',
];

/** Rules made of the parts Tasks' docs name: intervals, weekdays, days of the month, months. */
function ruleSpace(): string[] {
    const out: string[] = [];
    for (const n of ['', '2 ', '3 ', '12 ']) {
        for (const unit of ['day', 'week', 'month', 'year']) out.push(`every ${n}${unit}${n ? 's' : ''}`);
    }
    for (const on of ['Monday', 'Friday', 'Saturday, Sunday', 'Monday, Wednesday, Friday']) {
        out.push(`every week on ${on}`, `every 2 weeks on ${on}`, `every ${on}`);
    }
    for (const on of ['1st', '15th', '29th', '30th', '31st', 'last', '2nd last', 'last Friday', '1st Monday', '3rd Tuesday', '2nd last Sunday']) {
        out.push(`every month on the ${on}`, `every 3 months on the ${on}`);
    }
    for (const month of ['January', 'February', 'December', 'January, July']) {
        for (const on of ['', ' on the 29th', ' on the last', ' on the 1st Monday', ' on the 31st']) out.push(`every ${month}${on}`);
    }
    for (const rule of ['every day', 'every 2 weeks on Friday', 'every month on the last', 'every year', 'every weekday']) {
        out.push(`${rule} when done`);
    }
    out.push('every weekday', 'every year on February 29', 'every 4 years', 'every 10 days');
    return out;
}

function generated(count: number): string[] {
    const { next, pick } = rng(20261210);
    const descriptions = [
        'Buy milk',
        'Call #mom about the trip',
        'Fix `📅 2026-01-01` in code',
        'Read [[Some Note]]',
        'Plan #work/q1 offsite',
        'Café für Ärzte',
        'a',
        'Pay rent 📅 2025-12-01 early',
        'Write #42 report',
        'Water plants ⏫ twice',
        'Ask about 🔁 every day schedule',
        'Text with trailing space ',
        '*emphasis* and **bold**',
        'Email http://example.com/page#anchor',
        'Mid 🆔 abc text',
    ];
    const statuses = [' ', ' ', ' ', 'x', 'X', '/', '-', '>', '<', '!', '?', '*', 'Q', 'b', '1', 'ä'];
    const markers = ['-', '-', '-', '*', '+', '1.', '2)'];
    const dates = ['2026-12-10', '2027-01-31', '2024-02-29', '2026-02-30', '2026-13-01', '0001-01-01'];
    const pads = [' ', ' ', ' ', '', '  ', '\t'];
    const glues = [' ', ' ', ' ', '  ', '\t'];
    const dateEmoji: [string, string[]][] = [
        ['due', ['📅', '📆', '🗓', '🗓\uFE0F']],
        ['scheduled', ['⏳', '⌛']],
        ['start', ['🛫']],
        ['created', ['➕']],
        ['done', ['✅']],
        ['cancelled', ['❌']],
    ];
    const component = (): string => {
        const kind = Math.floor(next() * 12);
        if (kind < 6) {
            const [, emoji] = dateEmoji[kind];
            return pick(emoji) + pick(pads) + pick(dates);
        }
        if (kind === 6) return pick(['🔺', '⏫', '🔼', '🔽', '⏬', '⏫\uFE0F']);
        if (kind === 7) return '🔁' + pick(pads) + pick(RULES);
        if (kind === 8) return '🆔' + pick(pads) + pick(['abc123', 'x_y-z', 'a', 'é']);
        if (kind === 9) return '⛔' + pick(pads) + pick(['abc123', 'a1,b2', 'a, b ,c', 'a,', 'a,,b']);
        if (kind === 10) return '🏁' + pick(pads) + pick(['delete', 'keep', 'foo']);
        return pick(['#tag', '#a/b', '#42', '#x-y_z']);
    };
    const lodeOwn = () =>
        pick(['[time:: 09:00]', '[time:: 9:00, 21:00]', '[until:: 2027-03-01]', '[next:: 21:00]', '(owner:: Ana)']);
    const out: string[] = [];
    for (let i = 0; i < count; i++) {
        const parts: string[] = [pick(descriptions)];
        if (next() < 0.25) parts.push(lodeOwn());
        const n = Math.floor(next() * 6);
        for (let k = 0; k < n; k++) parts.push(component());
        if (next() < 0.1) parts.push(lodeOwn());
        if (next() < 0.08) parts.push(pick(['then more words', 'x', '!']));
        if (next() < 0.1) parts.push('^' + pick(['blk1', 'a-b', 'X9']));
        let body = parts[0];
        for (const p of parts.slice(1)) body += pick(glues) + p;
        if (next() < 0.1) body += pick([' ', '  ', '\t']);
        out.push(`${pick(markers)} [${pick(statuses)}] ${body}`);
    }
    return out;
}

const sources: [string, string[]][] = [
    ['tasks-tests', quoted([join(tasksDir, 'tests')], /\.(ts|json)$/, true)],
    ['tasks-docs', quoted([join(tasksDir, 'docs'), join(tasksDir, 'resources')], /\.md$/, false)],
    ['example-workspace', quoted([join(REPO, 'example-workspace')], /\.md$/, false)],
    ['generated', generated(4000)],
];
const seen = new Set<string>();
const corpus: { line: string; source: string }[] = [];
for (const [source, lines] of sources) {
    for (const line of lines) {
        if (seen.has(line)) continue;
        seen.add(line);
        corpus.push({ line, source });
    }
}

// ---------------------------------------------------------------------------------------------
// Both readings.

type Reading = {
    task: boolean;
    status: string | null;
    description: string;
    block: string | null;
    fields: Record<string, string>;
};

const TASKS_FIELDS = [
    'due',
    'scheduled',
    'start',
    'created',
    'done',
    'cancelled',
    'priority',
    'recurrence',
    'id',
    'dependsOn',
    'onCompletion',
];

// Blank lines between the items keep each line its own list item.
writeFileSync(join(work, 'ws', 'corpus.md'), corpus.map((c) => c.line).join('\n\n') + '\n');
const lodeNote = JSON.parse(run(lodeBin, ['note', join(work, 'ws'), 'corpus.md']));
const byLine = new Map<number, any>();
for (const item of lodeNote.note.items) byLine.set(item.line, item);

const rulesIn = new Set<string>([...RULES, ...ruleSpace()]);
const FROM = ['2026-12-10', '2027-01-31', '2024-02-29', '2026-08-31', '2026-12-31', '2027-03-01'];

function tasksRead(lines: string[], rules: { rule: string; from: string }[]) {
    writeFileSync(join(work, 'tasks-in.json'), JSON.stringify({ lines, rules }));
    const driver = join(tasksDir, 'lode-tasks-driver.ts');
    writeFileSync(driver, readFileSync(join(HERE, 'tasks-driver.ts')));
    return JSON.parse(
        run('bun', ['--tsconfig-override', 'lode-tsconfig.json', driver, join(work, 'tasks-in.json')], {
            cwd: tasksDir,
            env: { TZ: 'UTC' },
        }),
    );
}

const tasksLines = tasksRead(
    corpus.map((c) => c.line),
    [],
).lines;

const squash = (s: string) => s.split(/\s+/).filter(Boolean).join(' ');

function fromTasks(r: any): Reading {
    if (r === null) return { task: false, status: null, description: '', block: null, fields: {} };
    return { task: true, status: r.status, description: squash(r.description), block: r.blockLink, fields: r.fields };
}

function fromLode(item: any): Reading {
    if (!item || item.kind !== 'task')
        return { task: false, status: null, description: '', block: null, fields: {} };
    const fields: Record<string, string> = {};
    for (const name of TASKS_FIELDS) {
        const v = item.fields?.[name];
        if (v !== undefined) fields[name] = name === 'dependsOn' ? v.replace(/[ \t]/g, '') : v;
    }
    return { task: true, status: item.status, description: squash(item.text), block: item.block_id ?? null, fields };
}

type Divergence = { kind: string; line: string; source: string; tasks: string; lode: string };
const divergences: Divergence[] = [];
const show = (v: unknown) => (v === undefined || v === null ? '∅' : String(v));

corpus.forEach(({ line, source }, i) => {
    const t = fromTasks(tasksLines[i]);
    const l = fromLode(byLine.get(2 * i));
    const add = (kind: string, tv: unknown, lv: unknown) =>
        divergences.push({ kind, line, source, tasks: show(tv), lode: show(lv) });
    if (t.task !== l.task) return add('task', t.task, l.task);
    if (!t.task) return;
    if (t.status !== l.status) add('status', t.status, l.status);
    if (t.description !== l.description) add('description', t.description, l.description);
    if (t.block !== l.block) add('block-id', t.block, l.block);
    for (const name of TASKS_FIELDS) {
        if (t.fields[name] !== l.fields[name]) add(`field:${name}`, t.fields[name], l.fields[name]);
    }
    if (t.fields.recurrence) rulesIn.add(t.fields.recurrence);
});

// ---------------------------------------------------------------------------------------------
// Repeat rules: which each accepts, and the next five days from each start.

const cases = [...rulesIn].flatMap((rule) => FROM.map((from) => ({ rule, from })));
const tasksRules = tasksRead([], cases).rules;

async function lodeRepeat(c: { rule: string; from: string }) {
    return new Promise<{ accepted: boolean; next: string[] }>((done) => {
        const p = spawn(lodeBin, ['repeat', c.rule, '--from', c.from, '-n', '5']);
        let out = '';
        p.stdout.on('data', (d) => (out += d));
        p.on('close', (code) =>
            done(code === 0 ? { accepted: true, next: JSON.parse(out) } : { accepted: false, next: [] }),
        );
    });
}
const lodeRules: { accepted: boolean; next: string[] }[] = new Array(cases.length);
let at = 0;
await Promise.all(
    Array.from({ length: 4 }, async () => {
        while (at < cases.length) {
            const i = at++;
            lodeRules[i] = await lodeRepeat(cases[i]);
        }
    }),
);
let bothAccept = 0;
cases.forEach((c, i) => {
    const t = tasksRules[i];
    const l = lodeRules[i];
    const line = `🔁 ${c.rule} from ${c.from}`;
    if (t.accepted !== l.accepted) {
        const tasks = t.accepted ? `${t.text}: ${t.next.join(' ')}` : 'refused';
        divergences.push({ kind: 'repeat:accepts', line, source: 'rules', tasks, lode: show(l.accepted) });
        return;
    }
    if (!t.accepted) return;
    bothAccept++;
    if (t.next.join(' ') !== l.next.join(' ')) {
        divergences.push({ kind: 'repeat:days', line, source: 'rules', tasks: t.next.join(' '), lode: l.next.join(' ') });
    }
});

// ---------------------------------------------------------------------------------------------
// The allowlist and the report.

type Entry = { kind: string; line?: string; tasks?: string; lode?: string; strip?: string; why: string };
const allow: Entry[] = JSON.parse(readFileSync(join(HERE, 'allowlist.json'), 'utf8'));
const used = new Array(allow.length).fill(0);

function explained(d: Divergence): number {
    return allow.findIndex((e) => {
        if (e.kind !== d.kind) return false;
        if (e.line && !new RegExp(e.line, 'u').test(d.line)) return false;
        if (e.tasks && !new RegExp(e.tasks, 'u').test(d.tasks)) return false;
        if (e.lode && !new RegExp(e.lode, 'u').test(d.lode)) return false;
        if (e.strip && squash(d.tasks.replace(new RegExp(e.strip, 'gu'), ' ')) !== d.lode) return false;
        return true;
    });
}

const groups = new Map<string, Divergence[]>();
const open: Divergence[] = [];
for (const d of divergences) {
    const e = explained(d);
    if (e >= 0) used[e]++;
    else open.push(d);
    const key = `${e >= 0 ? 'allowed' : 'OPEN'} ${d.kind}${e >= 0 ? `: ${allow[e].why}` : ''}`;
    groups.set(key, [...(groups.get(key) ?? []), d]);
}

const dump = flag('--dump');
if (dump) writeFileSync(dump, JSON.stringify(divergences, null, 1));

const bySource = new Map<string, number>();
for (const c of corpus) bySource.set(c.source, (bySource.get(c.source) ?? 0) + 1);
console.log(`Tasks plugin ${tasksDir.split('-').pop()} against lode`);
console.log(
    `corpus: ${corpus.length} lines (${[...bySource].map(([s, n]) => `${s} ${n}`).join(', ')}); ` +
        `${cases.length} rule cases (${rulesIn.size} rules x ${FROM.length} starts), ${bothAccept} accepted by both`,
);
for (const [key, ds] of [...groups].sort()) {
    console.log(`\n${ds.length}  ${key}`);
    for (const d of ds.slice(0, SHOW)) {
        console.log(`    ${JSON.stringify(d.line)}\n      tasks: ${JSON.stringify(d.tasks)}\n      lode:  ${JSON.stringify(d.lode)}`);
    }
}
const stale = allow.filter((_, i) => used[i] === 0);
for (const e of stale) console.log(`\nstale allowlist entry, explains nothing: ${JSON.stringify(e)}`);
console.log(`\n${divergences.length} divergences, ${open.length} unexplained, ${stale.length} stale allowlist entries`);
process.exit(open.length > 0 || stale.length > 0 ? 1 : 0);
