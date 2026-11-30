#!/usr/bin/env bash
# kripke against TLC on models made to fail from tlaplus/Examples' passing
# ones (docs/ROADMAP.md, C2): each extended with the invariant
# `TLCGet("level") < d`, d half its recorded depth (`kripke-oracle
# variants`), so that both stop partway with one shortest counterexample,
# compared step by step at one worker. Each model that differs is compared
# with corpus/variants.txt, which gives each known difference under its
# cause; the script exits 1 on one not listed there and on one listed there
# that no longer differs.
#
# Usage: scripts/variants.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_CORPUS_EXAMPLES   a tlaplus/Examples checkout (needed)
#   KRIPKE_TLC_JAR           tla2tools.jar (needed, with java on the PATH)
#   KRIPKE_TLC_CLASS_PATH    CommunityModules-deps.jar, KRIPKE_TLC_LIBRARY
#                            the TLAPS modules and KRIPKE_TLA_LIBRARY both,
#                            as for scripts/examples-quick.sh
#   KRIPKE_VARIANTS_RUNTIME  the models TLC checks within this many seconds
#                            by their manifests (default 300)
#   KRIPKE_ORACLE            the kripke-oracle binary (default
#                            target/release/kripke-oracle)
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
: "${KRIPKE_CORPUS_EXAMPLES:?names a tlaplus/Examples checkout}"
: "${KRIPKE_TLC_JAR:?names tla2tools.jar}"
runtime=${KRIPKE_VARIANTS_RUNTIME:-300}

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
"$oracle" variants --corpus corpus/examples.toml --max-runtime "$runtime" \
    --out "$scratch/variants" > "$scratch/written"
cat "$scratch/written"
export KRIPKE_CORPUS_VARIANTS=$scratch/variants

# The oracle exits 1 when a model differs: the list decides instead.
"$oracle" compare --corpus "$scratch/variants/variants.toml" --reference tlc \
    --candidate kripke --kripke "$kripke" --heap 4g --run-missing --workers 1 \
    --timeout 300 --cache "$scratch/cache" > "$scratch/log" 2>&1 || true
if ! grep -q '^kripke against tlc:' "$scratch/log"; then
    tail -n 20 "$scratch/log"
    echo "variants: the comparison did not finish" >&2
    exit 1
fi
tail -n 1 "$scratch/log"
key() { sed -E -e 's/^([^ ]+) +DIFFERENT.*/\1 DIFFERENT/' | LC_ALL=C sort; }
{ grep -e ' DIFFERENT' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/variants.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "variants: results differ from corpus/variants.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
