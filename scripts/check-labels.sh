#!/usr/bin/env bash
# Checks that the issue forms load as YAML, and that their dropdowns copy
# scripts/labels.sh, the one list of labels: GitHub can't read that file, so the
# forms write the options out.
# The finding form's severities ("sev:<level>: <its meaning>"), reaches
# ("reach:<level>: <its meaning>", all but reach:contrived, as labels.sh says)
# and areas, and the root form's causes and areas, must be labels.sh's sev:,
# reach:, area: and cause: lines, in its order. Every tracked file is in an
# area or on labels.sh's unmapped list, each area has paths, and each path and
# unmapped pattern matches a file, so a new or moved directory can't quietly
# go unlabelled. Hyphenated findings pipeline status labels stay in
# CONTRIBUTING.md, scripts/labels.sh, scripts/file-finding.sh, .github/, and
# .claude/skills/, and plain-word ones stay out of --label/label: queries
# elsewhere. CI runs it; it prints each difference and fails.
#
#   scripts/check-labels.sh
set -euo pipefail
cd "$(dirname "$0")/.."

forms=.github/ISSUE_TEMPLATE
fails=0

# Each form loads as YAML. GitHub drops a form it can't parse without a word,
# and the awk below reads lines, so it can't tell (mayordomo #77). It needs
# python3 with PyYAML, or uv to fetch it.
if python3 -c 'import yaml' 2>/dev/null; then
    python=(python3)
elif command -v uv >/dev/null; then
    python=(uv run -q --with pyyaml python)
else
    echo "checking the issue forms needs python3 with PyYAML, or uv: install one" >&2
    exit 1
fi
"${python[@]}" -c '
import sys, yaml
bad = 0
for form in sys.argv[1:]:
    try:
        yaml.safe_load(open(form))
    except yaml.YAMLError as e:
        print(f"{form} is not valid YAML, so GitHub drops the form: {e}", file=sys.stderr)
        bad = 1
sys.exit(bad)
' "$forms"/*.yml || fails=1

# The label lines of one prefix, as name|description, in labels.sh's order.
labels() { sed -n "s/^\($1:[^|]*\)|[^|]*|\([^|]*\).*/\1|\2/p" scripts/labels.sh; }

# A dropdown's options, one per line: FORM ID. Either `options: [a, b]` or a
# list of `- option` lines under `options:`; quotes are dropped.
options() {
    awk -v id="$2" '
        $1 == "id:" { inside = ($2 == id); listing = 0; next }
        inside && $1 == "options:" {
            if ($0 ~ /\[/) {
                line = $0; sub(/^[^[]*\[/, "", line); sub(/\].*/, "", line)
                n = split(line, parts, /, */)
                for (i = 1; i <= n; i++) print parts[i]
                inside = 0
            } else listing = 1
            next
        }
        listing && /^ *- / { line = $0; sub(/^ *- */, "", line); gsub(/^"|"$/, "", line); print line; next }
        listing { listing = 0; inside = 0 }
    ' "$forms/$1"
}

same() { # WHAT WANT GOT
    if [[ $2 != "$3" ]]; then
        echo "$1 doesn't copy scripts/labels.sh:" >&2
        { diff <(echo "$2") <(echo "$3") || true; } | sed -n 's/^</  labels.sh:/p; s/^>/  the form: /p' >&2
        fails=1
    fi
}

# A severity's or a reach's option is its label and its meaning, the meaning
# starting lower case.
meanings() {
    labels "$1" | while IFS='|' read -r name description; do
        echo "$name: ${description,}"
    done
}
want_sev=$(meanings sev)
want_reach=$(meanings reach | grep -v '^reach:contrived:')
want_area=$(labels area | sed 's/^area:\([^|]*\)|.*/\1/')
want_cause=$(labels cause | cut -d'|' -f1)

same "finding.yml's severity" "$want_sev" "$(options finding.yml severity)"
same "finding.yml's reach" "$want_reach" "$(options finding.yml reach)"
same "finding.yml's area" "$want_area" "$(options finding.yml area)"
same "root.yml's cause" "$want_cause" "$(options root.yml cause)"
same "root.yml's area" "$want_area" "$(options root.yml area)"

[[ -n $want_sev && -n $want_reach && -n $want_area && -n $want_cause ]] ||
    { echo "scripts/labels.sh has no sev:, reach:, area: or cause: lines" >&2; fails=1; }

# Each area's paths, the fifth field, and the unmapped patterns
# ("# unmapped: <pattern>: <why>"): an area has at least one path, and each
# pattern matches a file.
mapfile -d '' -t files < <(git ls-files -z)
globs_all=()
matches_a_file() { # PATTERN
    local file
    for file in "${files[@]}"; do
        # shellcheck disable=SC2053 # the pattern is meant to match as a glob
        if [[ $file == $1 ]]; then
            return 0
        fi
    done
    return 1
}
while IFS='|' read -r name _ _ _ patterns; do
    [[ $name == area:* ]] || continue
    read -ra globs <<<"$patterns"
    if ((${#globs[@]} == 0)); then
        echo "$name has no paths in scripts/labels.sh" >&2
        fails=1
    fi
    for pattern in "${globs[@]}"; do
        if ! matches_a_file "$pattern"; then
            echo "$name's path $pattern matches no file in the repo" >&2
            fails=1
        fi
    done
    globs_all+=("${globs[@]}")
done <scripts/labels.sh
while IFS= read -r pattern; do
    if ! matches_a_file "$pattern"; then
        echo "the unmapped pattern $pattern matches no file in the repo" >&2
        fails=1
    fi
    globs_all+=("$pattern")
done < <(sed -n 's/^# unmapped: \([^:]*\): .*/\1/p' scripts/labels.sh)

# Every tracked file: in an area, or on the unmapped list.
for file in "${files[@]}"; do
    for pattern in "${globs_all[@]}"; do
        # shellcheck disable=SC2053 # the pattern is meant to match as a glob
        if [[ $file == $pattern ]]; then
            continue 2
        fi
    done
    echo "$file is in no area and not on the unmapped list in scripts/labels.sh" >&2
    fails=1
done

# Findings pipeline status labels from scripts/labels.sh: hyphenated labels
# (needs-5whys, candidate-root) must not appear outside CONTRIBUTING.md,
# scripts/labels.sh, scripts/check-labels.sh, scripts/file-finding.sh,
# .github/, and .claude/skills/; plain-word labels (rooted, scheduled) must
# not appear in --label / label: queries outside those paths.
mapfile -t status_labels < <(
    awk '
        /^# Where a finding or a root cause stands\./ { in_sec = 1; next }
        in_sec && /^$/ { in_sec = 0 }
        in_sec && /^[^#]/ { split($0, a, "|"); print a[1] }
    ' scripts/labels.sh
)
if ((${#status_labels[@]} == 0)); then
    echo "scripts/labels.sh has no status labels under '# Where a finding or a root cause stands.'" >&2
    fails=1
else
    hyphen_re=""
    plain_re=""
    for lbl in "${status_labels[@]}"; do
        if [[ $lbl == *-* ]]; then
            hyphen_re="${hyphen_re:+${hyphen_re}|}${lbl}"
        else
            plain_re="${plain_re:+${plain_re}|}${lbl}"
        fi
    done
    exempt=(
        .
        ':!CONTRIBUTING.md'
        ':!scripts/labels.sh'
        ':!scripts/check-labels.sh'
        ':!scripts/file-finding.sh'
        ':!.github/*'
        ':!.claude/skills/*'
    )
    if [[ -n $hyphen_re ]]; then
        rc=0
        LC_ALL=C git grep -InE -e "(^|[^[:alnum:]_-])(${hyphen_re})([^[:alnum:]_-]|$)" -- "${exempt[@]}" >&2 || rc=$?
        if ((rc == 0)); then
            echo "findings pipeline status label named outside the paths LESSONS.md (#553) allows, listed in exempt in scripts/check-labels.sh" >&2
            fails=1
        elif ((rc > 1)); then
            echo "git grep failed while checking hyphenated status labels (exit $rc)" >&2
            fails=1
        fi
    fi
    if [[ -n $plain_re ]]; then
        rc=0
        LC_ALL=C git grep -InE -e "(--label(=|[[:space:]]+)|label:)([^[:space:]]*,)?['\"]?(${plain_re})([^[:alnum:]_-]|$)" -- "${exempt[@]}" >&2 || rc=$?
        if ((rc == 0)); then
            echo "findings pipeline status label queried outside the paths LESSONS.md (#553) allows, listed in exempt in scripts/check-labels.sh" >&2
            fails=1
        elif ((rc > 1)); then
            echo "git grep failed while checking plain-word status label queries (exit $rc)" >&2
            fails=1
        fi
    fi
fi

((fails == 0)) && echo "the forms copy scripts/labels.sh, every file is in an area or unmapped, and status-label guards pass"
exit $fails
