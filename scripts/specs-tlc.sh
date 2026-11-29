#!/usr/bin/env bash
# TLC run on the models of tests/specs (corpus/specs.toml), and kripke's
# verdict, violated name, counts and depth compared with what it finds: the
# comparison with TLC itself, where the tests compare with results written
# down when they were made. With TLC's newest build, this is how a change
# of TLC's shows: each model that differs is compared with
# corpus/specs-tlc.txt, the differences from the newest build with a known
# cause, and the script exits 1 on one not listed there, or listed and not
# found.
#
# Usage: scripts/specs-tlc.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_TLC_JAR          tla2tools.jar (needed, with java on the PATH)
#   KRIPKE_TLC_CLASS_PATH   CommunityModules-deps.jar, for the models that
#                           use its Java overrides (needed)
#   KRIPKE_ORACLE           the kripke-oracle binary (default
#                           target/release/kripke-oracle)
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
: "${KRIPKE_TLC_JAR:?names tla2tools.jar}"
: "${KRIPKE_TLC_CLASS_PATH:?names CommunityModules-deps.jar}"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
# The oracle exits 1 when a model differs; its last line says how many.
"$oracle" compare --corpus corpus/specs.toml --root "$PWD/tests/specs" \
    --reference tlc --candidate kripke --kripke "$kripke" --run-missing \
    --workers 1 --timeout 300 --cache "$scratch/cache" > "$scratch/log" 2>&1 || true
if ! grep -q '^kripke against tlc:' "$scratch/log"; then
    cat "$scratch/log"
    echo "specs-tlc: the comparison did not finish" >&2
    exit 1
fi
tail -n 1 "$scratch/log"
# Each line not the same, by its model's name and what it is, against the
# list of those with a known cause.
key() { sed -E -e 's/^([^ ]+) +(DIFFERENT|NOT COMPARED|MISSING).*/\1 \2/' | LC_ALL=C sort; }
{ grep -v -e ' same: ' -e '^kripke against tlc:' -e '^corpus ' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/specs-tlc.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "specs-tlc: results differ from corpus/specs-tlc.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
