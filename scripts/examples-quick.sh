#!/usr/bin/env bash
# kripke on the tlaplus/Examples models TLC checks in at most 10 seconds
# (their manifests' runtime), against the results those manifests record
# (ROADMAP R6). Every model whose result is not the same must be listed,
# with that same line, in corpus/examples-quick.txt, which gives each one's
# cause; a model listed there and now the same fails too, so the list is
# kept to what is left.
#
# Usage: scripts/examples-quick.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_CORPUS_EXAMPLES  a checkout of tlaplus/Examples (needed)
#   KRIPKE_TLA_LIBRARY      CommunityModules' and the TLAPS library's
#                           modules, as for kripke
#   KRIPKE_ORACLE           the kripke-oracle binary (default
#                           target/release/kripke-oracle)
#   KRIPKE_QUICK_WORKERS    workers for each model (default 1, as the
#                           manifests record MCDieHardest)
# The records are made in a scratch directory and removed: nothing is
# reused from an earlier run.
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
: "${KRIPKE_CORPUS_EXAMPLES:?names a checkout of tlaplus/Examples}"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
# The oracle exits 1 when a model differs: the list decides instead.
"$oracle" compare --corpus corpus/examples.toml --reference manifest \
    --candidate kripke --kripke "$kripke" --run-missing --max-runtime 10 \
    --workers "${KRIPKE_QUICK_WORKERS:-1}" --timeout 120 --cache "$scratch/cache" \
    > "$scratch/log" 2>&1 || true
if ! grep -q '^kripke against the recorded results:' "$scratch/log"; then
    cat "$scratch/log"
    echo "examples-quick: the comparison did not finish" >&2
    exit 1
fi
tail -n 1 "$scratch/log"
# Each line not the same, its columns as one space, without the time.
normal() { sed -e 's/ in [0-9.]* s$//' -e 's/  */ /g'; }
{ grep -v -e ' same: ' -e '^kripke against' "$scratch/log" || true; } | normal | sort > "$scratch/got"
# Without the `\r` a CRLF checkout (Git for Windows' default) leaves.
{ tr -d '\r' < corpus/examples-quick.txt | grep -v -e '^#' -e '^$' || true; } | normal | sort > "$scratch/want"
if ! diff -u "$scratch/want" "$scratch/got"; then
    echo "examples-quick: results differ from corpus/examples-quick.txt (- listed, + found)" >&2
    exit 1
fi
