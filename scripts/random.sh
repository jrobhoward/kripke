#!/usr/bin/env bash
# kripke against TLC on models made at random (docs/ROADMAP.md, C4 and C7,
# `kripke-oracle random`): constant expressions typed so that most evaluate
# (50 a model, their values the state a counterexample ends in), the same
# with subexpressions of other kinds (4 a model), specifications with an
# invariant, with fairness and temporal properties, and over model values
# with `SYMMETRY`, of two instances of a module beside them (one with
# parameters), and over nested values changed by `EXCEPT` paths, each compared at one worker on the verdict, the counts and
# a safety counterexample state by state. A model is made from its seed
# alone, so a difference is named by its model. Each model that differs is
# compared with corpus/random.txt, which gives each known difference under
# its cause; the script exits 1 on one not listed there and on one listed
# there that no longer differs.
#
# Usage: scripts/random.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_TLC_JAR           tla2tools.jar (needed, with java on the PATH)
#   KRIPKE_RANDOM_SEEDS      the last seed of each kind, first 1 (default
#                            "expressions=100 ill-typed=300 specs=300
#                            liveness=200 symmetry=100 instances=200
#                            nested=200")
#   KRIPKE_ORACLE            the kripke-oracle binary (default
#                            target/release/kripke-oracle)
#   KRIPKE_TLC_COMMUNITY_JAR the TLC build CommunityModules-deps.jar works
#                            with (2026.11.28): with KRIPKE_TLC_CLASS_PATH
#                            (that jar) and KRIPKE_TLA_LIBRARY (the
#                            modules), the expressions with CommunityModules'
#                            operators too, 20 a model (community=100)
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
: "${KRIPKE_TLC_JAR:?names tla2tools.jar}"
seeds=${KRIPKE_RANDOM_SEEDS:-expressions=100 ill-typed=300 specs=300 liveness=200 symmetry=100 instances=200 nested=200}

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
: > "$scratch/log"
for entry in $seeds; do
    kind=${entry%%=*}
    last=${entry#*=}
    "$oracle" random --kind "$kind" --first 1 --last "$last" --out "$scratch/$kind" > /dev/null
    export KRIPKE_CORPUS_RANDOM=$scratch/$kind

    # The oracle exits 1 when a model differs: the list decides instead.
    env -u KRIPKE_TLC_CLASS_PATH "$oracle" compare --corpus "$scratch/$kind/random.toml" --reference tlc \
        --candidate kripke --kripke "$kripke" --heap 2g --run-missing --workers 1 \
        --timeout 120 --cache "$scratch/cache" > "$scratch/$kind.log" 2>&1 || true
    if ! grep -q '^kripke against tlc:' "$scratch/$kind.log"; then
        tail -n 20 "$scratch/$kind.log"
        echo "random: the comparison of the $kind models did not finish" >&2
        exit 1
    fi
    echo "$kind: $(tail -n 1 "$scratch/$kind.log")"
    cat "$scratch/$kind.log" >> "$scratch/log"
done
# CommunityModules' operators, with the TLC build their jar works with.
if [ -n "${KRIPKE_TLC_COMMUNITY_JAR:-}" ] && [ -n "${KRIPKE_TLC_CLASS_PATH:-}" ]; then
    "$oracle" random --kind community --first 1 --last 100 --out "$scratch/community" > /dev/null
    export KRIPKE_CORPUS_RANDOM=$scratch/community
    KRIPKE_TLC_JAR=$KRIPKE_TLC_COMMUNITY_JAR "$oracle" compare \
        --corpus "$scratch/community/random.toml" --reference tlc --candidate kripke \
        --kripke "$kripke" --heap 2g --run-missing --workers 1 --timeout 120 \
        --cache "$scratch/cache-community" > "$scratch/community.log" 2>&1 || true
    if ! grep -q '^kripke against tlc:' "$scratch/community.log"; then
        tail -n 20 "$scratch/community.log"
        echo "random: the comparison of the community models did not finish" >&2
        exit 1
    fi
    echo "community: $(tail -n 1 "$scratch/community.log")"
    cat "$scratch/community.log" >> "$scratch/log"
fi
key() { sed -E -e 's/^([^ ]+) +DIFFERENT.*/\1 DIFFERENT/' | LC_ALL=C sort; }
{ grep -e ' DIFFERENT' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/random.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "random: results differ from corpus/random.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
