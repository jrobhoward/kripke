#!/usr/bin/env bash
# kripke at one worker against kripke at several, on the quick models of
# tlaplus/Examples (TLC's runtime at most 10 seconds): the whole output of
# each, verdict, counts, depth and every state of a counterexample, with the
# times and the number of workers taken out. A result that depends on the
# number of workers is a line of this script's output; it exits 1 when there
# is one that corpus/workers-differ.txt does not list.
#
# Usage: scripts/workers-compare.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_CORPUS_EXAMPLES  a checkout of tlaplus/Examples (needed)
#   KRIPKE_TLA_LIBRARY      CommunityModules' and the TLAPS library's
#                           modules, for the models that use them
#   KRIPKE_ORACLE           the kripke-oracle binary (default
#                           target/release/kripke-oracle)
#   KRIPKE_MANY_WORKERS     the several (default 8)
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
many=${KRIPKE_MANY_WORKERS:-8}
: "${KRIPKE_CORPUS_EXAMPLES:?names a checkout of tlaplus/Examples}"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
for workers in 1 "$many"; do
    # The oracle exits 1 when a run fails or times out: the logs decide.
    "$oracle" run --corpus corpus/examples.toml --oracle kripke --kripke "$kripke" \
        --max-runtime 10 --workers "$workers" --timeout 120 --cache "$scratch/cache" \
        > "$scratch/run-$workers.log" 2>&1 || true
done

# A run's output without what the number of workers and the clock change:
# the line that names the workers, the times, and a progress report made
# because a minute had passed.
normal() {
    tr -d '\r' < "$1" \
        | grep -v -e '^Running breadth-first search' -e 's/min)' -e '^Finished in ' \
        | sed -E -e 's/[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}/TIME/g' \
            -e 's/(Finished checking temporal properties in )[0-9a-z ]+ at/\1TIME at/'
}

same=0
: > "$scratch/got"
for dir in "$scratch"/cache/examples/*/; do
    model=$(basename "$dir")
    one="" several=""
    for record in "$dir"kripke-*.json; do
        [ -e "$record" ] || continue
        log=${record%.json}.log
        if grep -q '"workers": 1,' "$record"; then one=$log; else several=$log; fi
        if grep -q '"kind": "timeout"' "$record"; then
            one="" several=""
            echo "$model TIMED OUT" >> "$scratch/got"
            break
        fi
    done
    [ -n "$one" ] && [ -n "$several" ] || continue
    if diff -q <(normal "$one") <(normal "$several") > /dev/null; then
        same=$((same + 1))
    else
        first=$(diff <(normal "$one") <(normal "$several") | grep -m1 '^[<>]' | cut -c1-120 || true)
        echo "$model DIFFERENT: $first" >> "$scratch/got"
        diff <(normal "$one") <(normal "$several") | head -20 > "$scratch/$model.diff" || true
    fi
done
other=$(wc -l < "$scratch/got")
echo "kripke at 1 worker against $many: $same the same, $other not"

# Each line not the same, against the list of those with a known cause.
key() { sed -e 's/ DIFFERENT: .*/ DIFFERENT/' | sort; }
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/workers-differ.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    cat "$scratch/got"
    echo "workers-compare: results differ from corpus/workers-differ.txt (- listed, + found)" >&2
    exit 1
fi
