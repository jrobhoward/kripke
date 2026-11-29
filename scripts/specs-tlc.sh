#!/usr/bin/env bash
# TLC run on the models of tests/specs (corpus/specs.toml), and kripke's
# verdict, violated name, counts and depth compared with what it finds: the
# comparison with TLC itself, where the tests compare with results written
# down when they were made. Exits 1 when a model differs. With TLC's newest
# build, this is how a change of TLC's shows.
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
if grep -v -e ' same: ' -e '^kripke against tlc:' -e '^corpus ' "$scratch/log" | grep .; then
    echo "specs-tlc: kripke's results are not TLC's on the models above" >&2
    exit 1
fi
