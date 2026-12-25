#!/usr/bin/env bash
# Checks that what the CLI says leaves through its one writer for each kind
# (root #554), which takes out or escapes what a terminal would act on: stderr
# only in say_err and JSON only in say_json, both in crates/cli/src/main.rs.
# So crates/cli/src holds one stderr write, no print!, println! or dbg!, one
# use of shown_json, no to_writer, and serializes JSON (serde_json::to_* or
# sorted::to_*) only inside say_json. CI runs it; it prints each problem and fails.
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
none '\bto_writer(_pretty)?\(' 'JSON is written past say_json'

# Every JSON serializer call in crates/cli/src (outside sorted.rs's own impl) must live inside say_json.
stray_json=$(awk '
    /^fn say_json[<(]/ { in_fn = 1 }
    in_fn && /^\}/ { in_fn = 0; next }
    /^[[:space:]]*\/\// { next }
    !in_fn && /(serde_json|sorted)::to_(string|string_pretty|vec|vec_pretty)\(/ {
        printf "%s:%d:%s\n", FILENAME, FNR, $0
    }
' crates/cli/src/main.rs)
other_json=$(grep -rnE '(serde_json|sorted)::to_(string|string_pretty|vec|vec_pretty)\(' \
    crates/cli/src --include='*.rs' --exclude='main.rs' --exclude='sorted.rs' \
    | grep -vE '^[^:]+:[0-9]+: *//' || true)
if [[ -n $stray_json || -n $other_json ]]; then
    printf 'JSON serialization belongs inside say_json alone; found:\n%s\n%s\n' "$stray_json" "$other_json" >&2
    fails=1
fi

((fails == 0)) && echo "the CLI writes stderr only in say_err and JSON only through say_json"
exit $fails
