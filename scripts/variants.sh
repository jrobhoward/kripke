#!/usr/bin/env bash
# kripke against TLC on variants of tlaplus/Examples' passing models
# (docs/ROADMAP.md, C2, `kripke-oracle variants`), compared step by step at
# one worker: level variants, each extended with the invariant
# `TLCGet("level") < d`, d half its recorded depth, so that both stop
# partway with one shortest counterexample; deadlock variants, those whose
# configuration turns deadlock checking off checked with it on; smaller
# variants, each integer constant of at least 2 made one less; and variants
# without fairness, a specification's `WF`/`SF` conjuncts taken out where it
# has properties (a lasso to compare). Each
# model that differs is compared with corpus/variants.txt, which gives each
# known difference under its cause; the script exits 1 on one not listed
# there and on one listed there that no longer differs.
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
: > "$scratch/log"
for kind in level deadlock smaller unfair; do
    env=KRIPKE_CORPUS_VARIANTS_$(echo "$kind" | tr '[:lower:]' '[:upper:]')
    "$oracle" variants --corpus corpus/examples.toml --max-runtime "$runtime" \
        --kind "$kind" --root-env "$env" --out "$scratch/$kind" > "$scratch/written"
    echo "$kind: $(cat "$scratch/written")"
    export "$env=$scratch/$kind"

    # The oracle exits 1 when a model differs: the list decides instead.
    "$oracle" compare --corpus "$scratch/$kind/variants.toml" --reference tlc \
        --candidate kripke --kripke "$kripke" --heap 4g --run-missing --workers 1 \
        --timeout 300 --cache "$scratch/cache" > "$scratch/$kind.log" 2>&1 || true
    if ! grep -q '^kripke against tlc:' "$scratch/$kind.log"; then
        tail -n 20 "$scratch/$kind.log"
        echo "variants: the comparison of the $kind variants did not finish" >&2
        exit 1
    fi
    echo "$kind: $(tail -n 1 "$scratch/$kind.log")"
    cat "$scratch/$kind.log" >> "$scratch/log"
done
key() { sed -E -e 's/^([^ ]+) +DIFFERENT.*/\1 DIFFERENT/' | LC_ALL=C sort; }
{ grep -e ' DIFFERENT' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/variants.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "variants: results differ from corpus/variants.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
