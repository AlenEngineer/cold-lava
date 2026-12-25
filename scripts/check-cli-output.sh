#!/usr/bin/env bash
# Checks that what the CLI says leaves through its one writer for each kind
# (root #554), which takes out or escapes what a terminal would act on: stderr
# only in say_err and JSON only in say_json, both in crates/cli/src/main.rs.
# So crates/cli/src holds one stderr write, no print!, println! or dbg!, one
# use of shown_json, and hands no serde_json text to write!, writeln! or
# write_all. It reads lines, so JSON put in a variable first and then written
# is the design review's to see. CI runs it; it prints each problem and fails.
#
#   scripts/check-cli-output.sh
set -euo pipefail
cd "$(dirname "$0")/.."

fails=0
# The code lines matching a pattern, as file:line:text, comments left out.
code() { grep -rnE "$1" crates/cli/src --include='*.rs' | grep -vE '^[^:]+:[0-9]+: *//' || true; }

one() { # PATTERN WHAT WRITER
    local found
    found=$(code "$1")
    if [[ $(grep -c . <<<"$found") -ne 1 ]]; then
        printf '%s belongs in %s alone, once; found:\n%s\n' "$2" "$3" "${found:-nothing}" >&2
        fails=1
    fi
}
none() { # PATTERN WHAT
    local found
    found=$(code "$1")
    if [[ -n $found ]]; then
        printf '%s:\n%s\n' "$2" "$found" >&2
        fails=1
    fi
}

one '\beprint(ln)?!|\bstderr\(\)' 'a write to stderr' say_err
one '\bshown_json\(' "the JSON writer's shown_json" say_json
none '(^|[^e[:alnum:]_])print(ln)?!|\bdbg!' 'print with print, say_json or say_err, not a macro'
none '(write(ln)?!|write_all).*(serde_json|sorted)::to_|\bto_writer(_pretty)?\(' \
    'JSON is written past say_json'

((fails == 0)) && echo "the CLI writes stderr only in say_err and JSON only through say_json"
exit $fails
