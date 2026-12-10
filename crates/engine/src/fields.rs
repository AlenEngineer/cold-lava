//! The Tasks plugin's emoji: which field each one writes. Reading a task and editing one both
//! go by this table.

/// The date fields, each with the emoji written before its date. The first is the one lode
/// writes; all of them are read.
pub const DATES: [(&str, &[&str]); 6] = [
    ("due", &["📅", "📆", "🗓"]),
    ("scheduled", &["⏳", "⌛"]),
    ("start", &["🛫"]),
    ("created", &["➕"]),
    ("done", &["✅"]),
    ("cancelled", &["❌"]),
];

/// Written before how a task recurs, which is read as `recurrence`: `🔁 every week`.
pub const RECURRENCE: &str = "🔁";

/// The fields written as an emoji and a word, each with the pattern of that word: a task's own
/// id (`🆔 abc123`), the ids of the tasks it waits for, at commas (`⛔ abc123,def456`), and what
/// becomes of it when it is done (`🏁 delete`).
pub const IDS: [(&str, &str, &str); 3] = [
    ("id", "🆔", "[A-Za-z0-9_-]+"),
    (
        "dependsOn",
        "⛔",
        "[A-Za-z0-9_-]+(?: *, *[A-Za-z0-9_-]+ *)*",
    ),
    ("onCompletion", "🏁", "[A-Za-z]+"),
];

/// The values of `priority`, highest first, each written as its emoji alone.
pub const PRIORITIES: [(&str, &str); 5] = [
    ("highest", "🔺"),
    ("high", "⏫"),
    ("medium", "🔼"),
    ("low", "🔽"),
    ("lowest", "⏬"),
];

/// The order the Tasks plugin tries its fields in, from the end of a line, `#` standing for a
/// tag, which it steps over. Its emoji fields are read only there: after the text, between tags.
pub const TRAILING: [&str; 12] = [
    "priority",
    "done",
    "cancelled",
    "due",
    "scheduled",
    "start",
    "created",
    "recurrence",
    "onCompletion",
    "#",
    "id",
    "dependsOn",
];

/// lode's own fields, for what the Tasks plugin has no emoji for. They are Dataview fields
/// (`[time:: 09:00]`), which lode writes before the Tasks emoji: the Tasks plugin reads its emoji
/// only at the end of a line.
///
/// The times of day a task is at: `09:00`, `09:00-10:15`, or several of those between commas.
pub const TIME: &str = "time";
/// Which of its times a task with several is at, when it isn't the first.
pub const NEXT: &str = "next";
/// The last day a repeating task recurs on, `YYYY-MM-DD`.
pub const UNTIL: &str = "until";

/// The emoji as a regex alternation, for a pattern that reads or finds them.
pub fn any<'a>(emoji: impl IntoIterator<Item = &'a str>) -> String {
    let escaped: Vec<String> = emoji.into_iter().map(regex::escape).collect();
    escaped.join("|")
}
