#!/usr/bin/env bash
# Checks that a result turned into a bool says why (root #648): in the crates'
# sources, .is_ok(), matches!(.., Ok(..)) and unwrap_or(false) throw away an
# error a person may have needed, so each has the reason in a // comment on its
# line or within the three lines above. A /// doc says what a function does,
# not why an error can go, so it doesn't count. #[cfg(test)] modules are left
# out. It can't tell a good reason from a bad one, and doesn't look for other
# ways to drop an error (.ok(), is_ok_and, if let Ok): the design review does.
# CI runs it; it prints each line without a reason and fails.
#
#   scripts/check-code-rules.sh
set -euo pipefail
cd "$(dirname "$0")/.."

mapfile -t files < <(git ls-files -- 'crates/*/src/*.rs')
if ((${#files[@]} == 0)); then
    echo "no crates/*/src/*.rs to check: this check can't find the sources" >&2
    exit 1
fi

bare=$(awk '
    FNR == 1 { reason = -9; test = in_test = in_matches = 0 }
    # rustfmt closes a module at the column it opens.
    in_test { if (/^}/) in_test = 0; next }
    test && /^(pub(\([a-z]+\))? )?mod .*\{$/ { in_test = 1; test = 0; next }
    { test = /^#\[cfg\(test\)\]$/ }

    /(^|[[:space:]])\/\/([^\/!]|$)/ { reason = FNR }
    /^[[:space:]]*\/\// { next }

    # A matches! too long for one line has its arguments on the lines below.
    in_matches && /^[[:space:]]*\)/ { in_matches = 0 }
    { drops = /\.is_ok\(\)|unwrap_or\(false\)|matches!\(.*[^[:alnum:]_]Ok\(/ }
    in_matches && /(^|[^[:alnum:]_])Ok\(/ { drops = 1 }
    /matches!\($/ { in_matches = 1 }

    drops && FNR - reason > 3 { printf "%s:%d:%s\n", FILENAME, FNR, $0 }
' "${files[@]}")

if [[ -n $bare ]]; then
    printf 'an error becomes a bool with no // reason within the three lines above:\n%s\n' "$bare" >&2
    exit 1
fi
echo "every .is_ok(), matches!(.., Ok(..)) and unwrap_or(false) in the crates says why"
