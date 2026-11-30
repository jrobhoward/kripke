#!/usr/bin/env bash
# kripke against TLC on TLC's own test models (tlaplus/tlaplus,
# tlatools/org.lamport.tlatools/test-model, MIT): each configuration that
# has a module of its name, run with both at one worker (with
# `-lncheck final` where it has properties, liveness checked after the
# search only, as kripke checks it) and compared (verdict, violated name,
# distinct states, depth). They are models
# kripke was not written against, many made to fail in a particular way.
# Each model that differs is compared with corpus/tlc-tests.txt, which
# gives each known difference under its cause; the script exits 1 on one
# not listed there and on one listed there that no longer differs. A model
# either checker does not finish in 30 s is not compared, and is counted.
#
# Usage: scripts/tlc-tests.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_CORPUS_TLC_TESTS  the test-model directory of a tlaplus/tlaplus
#                            checkout (needed), at the commit TLC's jar was
#                            built from: its first line names it (`rev:`)
#   KRIPKE_TLC_JAR           tla2tools.jar (needed, with java on the PATH)
#   KRIPKE_TLC_CLASS_PATH    CommunityModules-deps.jar, and KRIPKE_TLA_LIBRARY
#                            its modules unpacked, for the models that use
#                            them: the list was made with both
#   KRIPKE_ORACLE            the kripke-oracle binary (default
#                            target/release/kripke-oracle)
#   KRIPKE_TLC_TESTS_CACHE   where the runs' records are kept and reused
#                            (default: a directory removed at the end)
set -euo pipefail

if [ "${1:-}" = "--help" ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    exit 0
fi
cd "$(dirname "$0")/.."
kripke=${1:-target/release/kripke}
oracle=${KRIPKE_ORACLE:-target/release/kripke-oracle}
root=${KRIPKE_CORPUS_TLC_TESTS:?names the test-model directory of a tlaplus/tlaplus checkout}
: "${KRIPKE_TLC_JAR:?names tla2tools.jar}"

# Each run's address space capped at 16 GB (TLC's 2 GB heap fits): a set
# kripke lists whole (`RandomSubset(1, 1..MaxInt)`) then fails at once, as
# on a machine whose memory is short, instead of filling the memory of one
# that has it until the 30 s are up.
ulimit -v 16777216

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cache=${KRIPKE_TLC_TESTS_CACHE:-$scratch/cache}

# The manifest: a model for each NAME.cfg beside a NAME.tla, named by its
# directory and its name.
{
    printf 'name = "tlc-tests"\nroot_env = "KRIPKE_CORPUS_TLC_TESTS"\n\n'
    (cd "$root" && find . -name '*.cfg' | LC_ALL=C sort) | while read -r cfg; do
        dir=$(dirname "$cfg")
        dir=${dir#./}
        name=$(basename "$cfg" .cfg)
        [ -f "$root/$dir/$name.tla" ] || continue
        printf '[[group]]\ndir = "%s"\nspec = "%s.tla"\nconfigs = ["%s"]\n' "${dir:-.}" "$name" "$name"
        if [ "$dir" != "." ] && [ -n "$dir" ]; then
            printf 'prefix = "%s."\n' "$(printf '%s' "$dir" | tr '/' '.')"
        fi
        # Liveness after the search only, as kripke checks it: TLC's
        # check during the search runs when its timer says.
        if grep -qE '^[[:space:]]*PROPERT(Y|IES)' "$root/$cfg"; then
            printf 'options = ["-lncheck", "final"]\n'
        fi
        printf '\n'
    done
} > "$scratch/tlc-tests.toml"

# The oracle exits 1 when a model differs: the list decides instead.
"$oracle" compare --corpus "$scratch/tlc-tests.toml" --root "$(cd "$root" && pwd)" \
    --reference tlc --candidate kripke --kripke "$kripke" --heap 2g --run-missing \
    --workers 1 --timeout 30 --cache "$cache" > "$scratch/log" 2>&1 || true
if ! grep -q '^kripke against tlc:' "$scratch/log"; then
    tail -n 20 "$scratch/log"
    echo "tlc-tests: the comparison did not finish" >&2
    exit 1
fi
tail -n 1 "$scratch/log"
# Each model that differs, by its name.
key() { sed -E -e 's/^([^ ]+) +DIFFERENT.*/\1 DIFFERENT/' | LC_ALL=C sort; }
{ grep -e ' DIFFERENT' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/tlc-tests.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "tlc-tests: results differ from corpus/tlc-tests.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
