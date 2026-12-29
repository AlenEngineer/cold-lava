#!/usr/bin/env bash
# Files one finding as an issue (CONTRIBUTING.md, "Findings and root causes", step 1). The title
# comes from a file or stdin, so no shell expands a $$ or a backtick in it. Each label must be
# in scripts/labels.sh, and type:finding and needs-5whys are always added.
#
#   scripts/file-finding.sh TITLE_FILE BODY_FILE area:NAME... sev:LEVEL reach:LEVEL
#
# TITLE_FILE can be - for stdin. Run it inside the repo. Needs gh, logged in.
set -euo pipefail

die() { echo "file-finding.sh: $*" >&2; exit 2; }
(($# >= 5)) || die "usage: $0 TITLE_FILE BODY_FILE area:NAME... sev:LEVEL reach:LEVEL"

title=$(cat -- "$1")
body=$(realpath -- "$2")
shift 2
[[ $title == *[![:space:]]* && $title != *$'\n'* ]] || die "the title must be one line, not blank"
grep -q '[^[:space:]]' "$body" || die "the body is blank"

cd "$(git rev-parse --show-toplevel)"
known=$(sed -nE 's/^([^#|]+)\|[0-9a-f]{6}\|.*/\1/p' scripts/labels.sh)
areas=0 sevs=0 reaches=0
args=()
for label in type:finding needs-5whys "$@"; do
    grep -qxF -- "$label" <<<"$known" || die "$label is not a label in scripts/labels.sh"
    case $label in
    area:*) areas=$((areas + 1)) ;;
    sev:*) sevs=$((sevs + 1)) ;;
    reach:contrived) die "a reach:contrived finding is not filed: list it on the PR" ;;
    reach:*) reaches=$((reaches + 1)) ;;
    type:finding | needs-5whys) ;;
    *) die "$label is not an area, a severity or a reach" ;;
    esac
    args+=(--label "$label")
done
((areas >= 1 && sevs == 1 && reaches == 1)) || die "give an area, one severity and one reach"

gh issue create --title "$title" --body-file "$body" "${args[@]}"
