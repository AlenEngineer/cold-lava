// Reads task lines and repeat rules with the Tasks plugin's own code. `check.ts` copies this file
// into the fetched Tasks source, where its `Task/...` imports resolve, and runs it there:
//
//   bun --tsconfig-override lode-tsconfig.json ./lode-tasks-driver.ts INPUT.json
//
// INPUT is {"lines": [string], "rules": [{"rule": string, "from": "YYYY-MM-DD"}]}. Prints
// {"lines": [reading | null], "rules": [{"accepted": bool, "text": string, "next": [YYYY-MM-DD]}]},
// `next` being the due dates ticking the task five times in a row writes.
import { readFileSync } from 'node:fs';
import moment from 'moment';
import { Task } from 'Task/Task';
import { TaskLocation } from 'Task/TaskLocation';
import { TasksFile } from 'Scripting/TasksFile';
import { Recurrence } from 'Task/Recurrence';
import { Occurrence } from 'Task/Occurrence';
import { Priority } from 'Task/Priority';
import { DefaultTaskSerializer, DEFAULT_SYMBOLS } from 'TaskSerializer/DefaultTaskSerializer';

(globalThis as any).window = globalThis;
(globalThis as any).moment = moment;

const input = JSON.parse(readFileSync(process.argv[2], 'utf8'));

// The rule text Tasks cut from a line, which `deserialize` keeps only as a parsed Recurrence,
// null when the rule doesn't parse.
let ruleText: string | null = null;
const fromText = Recurrence.fromText.bind(Recurrence);
Recurrence.fromText = (args) => {
    ruleText = args.recurrenceRuleText;
    return fromText(args);
};

// The 🏁 word Tasks cut from a line, which it keeps only when it is `keep` or `delete`.
let onCompletionText: string | null = null;
const serializer = DefaultTaskSerializer.prototype as any;
const extractField = serializer.extractField;
serializer.extractField = function (state: { line: string }, regex: RegExp, setter: unknown) {
    const match = state.line.match(regex);
    if (match && regex === DEFAULT_SYMBOLS.TaskFormatRegularExpressions.onCompletionRegex) {
        onCompletionText = match[1];
    }
    return extractField.call(this, state, regex, setter);
};

const PRIORITY: Record<string, string> = {
    [Priority.Highest]: 'highest',
    [Priority.High]: 'high',
    [Priority.Medium]: 'medium',
    [Priority.Low]: 'low',
    [Priority.Lowest]: 'lowest',
};

function day(m: moment.Moment | null): string | null {
    if (m === null) return null;
    return m.isValid() ? m.format('YYYY-MM-DD') : String((m as any)._i);
}

const location = TaskLocation.fromUnknownPosition(new TasksFile('oracle.md'));

function read(line: string) {
    ruleText = null;
    onCompletionText = null;
    const task = Task.fromLine({ line, taskLocation: location, fallbackDate: null });
    if (task === null) return null;
    const fields: Record<string, string> = {};
    const dates: [string, moment.Moment | null][] = [
        ['due', task.dueDate],
        ['scheduled', task.scheduledDate],
        ['start', task.startDate],
        ['created', task.createdDate],
        ['done', task.doneDate],
        ['cancelled', task.cancelledDate],
    ];
    for (const [name, m] of dates) {
        const d = day(m);
        if (d !== null) fields[name] = d;
    }
    if (task.priority in PRIORITY) fields.priority = PRIORITY[task.priority];
    if (ruleText !== null) fields.recurrence = ruleText;
    if (task.id !== '') fields.id = task.id;
    if (task.dependsOn.length > 0) fields.dependsOn = task.dependsOn.join(',');
    if (onCompletionText !== null) fields.onCompletion = onCompletionText;
    return {
        status: task.status.symbol,
        description: task.description,
        blockLink: task.blockLink.trim().replace(/^\^/, '') || null,
        fields,
    };
}

function next(rule: string, from: string) {
    let due = moment(from, 'YYYY-MM-DD');
    const out: string[] = [];
    let text = '';
    for (let i = 0; i < 5; i++) {
        const recurrence = Recurrence.fromText({
            recurrenceRuleText: rule,
            occurrence: new Occurrence({ dueDate: due }),
        });
        if (recurrence === null) return { accepted: false, next: [] };
        if (i === 0) text = recurrence.toText();
        const after = recurrence.next(due.clone());
        if (after === null || after.dueDate === null) break;
        due = after.dueDate;
        out.push(due.format('YYYY-MM-DD'));
    }
    return { accepted: true, text, next: out };
}

process.stdout.write(
    JSON.stringify({
        lines: (input.lines ?? []).map(read),
        rules: (input.rules ?? []).map((r: { rule: string; from: string }) => next(r.rule, r.from)),
    }),
);
