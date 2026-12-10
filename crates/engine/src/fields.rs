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

/// The fields that name tasks, each with the emoji written before its value and the pattern of
/// that value: a task's own id (`🆔 abc123`), and the ids of the tasks it waits for, at commas
/// (`⛔ abc123,def456`).
pub const IDS: [(&str, &str, &str); 2] = [
    ("id", "🆔", "[A-Za-z0-9_-]+"),
    (
        "dependsOn",
        "⛔",
        "[A-Za-z0-9_-]+(?:[ \t]*,[ \t]*[A-Za-z0-9_-]+)*",
    ),
];

/// The values of `priority`, highest first, each written as its emoji alone.
pub const PRIORITIES: [(&str, &str); 5] = [
    ("highest", "🔺"),
    ("high", "⏫"),
    ("medium", "🔼"),
    ("low", "🔽"),
    ("lowest", "⏬"),
];

/// The emoji as a regex alternation, for a pattern that reads or finds them.
pub fn any<'a>(emoji: impl IntoIterator<Item = &'a str>) -> String {
    let escaped: Vec<String> = emoji.into_iter().map(regex::escape).collect();
    escaped.join("|")
}
