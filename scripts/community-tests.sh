#!/usr/bin/env bash
# kripke against TLC on CommunityModules' own tests (tlaplus/CommunityModules,
# tests/*Tests.tla, MIT): each module of assumptions checked under a wrapper
# with a one-state specification, so that a pass means every assumption held,
# with both at one worker. They exercise the operators kripke evaluates as
# TLC's Java overrides do. Each module that differs is compared with
# corpus/community-tests.txt, which gives each known difference under its
# cause; the script exits 1 on one not listed there and on one listed there
# that no longer differs. Left out: IOUtilsUnixTests, which runs commands, and
# GraphsTests, which passes 49 GB in kripke (ROADMAP E2).
#
# Usage: scripts/community-tests.sh [--help] [KRIPKE]
#   KRIPKE   the kripke binary (default target/release/kripke)
# Environment:
#   KRIPKE_CORPUS_COMMUNITY  a CommunityModules checkout (needed)
#   KRIPKE_TLC_JAR           tla2tools.jar (needed, with java on the PATH);
#                            the list was made with TLC 2026.11.28, whose
#                            overrides the jar below works with
#   KRIPKE_TLC_CLASS_PATH    CommunityModules-deps.jar (needed)
#   KRIPKE_TLA_LIBRARY       CommunityModules' modules unpacked, for kripke
#                            (needed); the tests' directory is added to it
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
root=${KRIPKE_CORPUS_COMMUNITY:?names a CommunityModules checkout}
: "${KRIPKE_TLC_JAR:?names tla2tools.jar}"
: "${KRIPKE_TLC_CLASS_PATH:?names CommunityModules-deps.jar}"
: "${KRIPKE_TLA_LIBRARY:?names the directory of CommunityModules modules}"
tests=$(cd "$root/tests" && pwd)

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
models=$scratch/models
mkdir -p "$models/build/tests" "$models/build/cbor/a/b/c"
# The paths the tests read and write are relative to the repository's root:
# `tests/...` and `build/...`.
ln -s "$tests" "$models/tests"

# A wrapper for each module of assumptions, and the manifest.
printf 'name = "community"\nroot_env = "KRIPKE_CORPUS_COMMUNITY_MODELS"\n' > "$scratch/community.toml"
for f in "$tests"/*Tests.tla; do
    t=$(basename "$f" .tla)
    case $t in AllTests | IOUtilsUnixTests | GraphsTests) continue ;; esac
    w=CM_$t
    printf -- '---- MODULE %s ----\nEXTENDS %s\nVARIABLE cm_x\nCM_Init == cm_x = 0\nCM_Next == UNCHANGED cm_x\n====\n' \
        "$w" "$t" > "$models/$w.tla"
    {
        printf 'INIT CM_Init\nNEXT CM_Next\n'
        if grep -q 'CONSTANT ModelValueConstant' "$f"; then
            printf 'CONSTANT ModelValueConstant = ModelValue\n'
        fi
    } > "$models/$w.cfg"
    printf '\n[[group]]\ndir = "."\nspec = "%s.tla"\nconfigs = ["%s"]\n' "$w" "$w" >> "$scratch/community.toml"
done

# What IOUtilsTests reads, as CommunityModules' build gives it.
export SOME_TEST_ENV_VAR=TLCFTW SOME_TEST_ENV_VAR_N23=23
export KRIPKE_CORPUS_COMMUNITY_MODELS=$models
export KRIPKE_TLC_LIBRARY=$tests
export KRIPKE_TLA_LIBRARY=$KRIPKE_TLA_LIBRARY:$tests

# The oracle exits 1 when a model differs: the list decides instead.
"$oracle" compare --corpus "$scratch/community.toml" --reference tlc --candidate kripke \
    --kripke "$kripke" --heap 4g --run-missing --workers 1 --timeout 300 \
    --cache "$scratch/cache" > "$scratch/log" 2>&1 || true
if ! grep -q '^kripke against tlc:' "$scratch/log"; then
    tail -n 20 "$scratch/log"
    echo "community-tests: the comparison did not finish" >&2
    exit 1
fi
tail -n 1 "$scratch/log"
key() { sed -E -e 's/^([^ ]+) +DIFFERENT.*/\1 DIFFERENT/' | LC_ALL=C sort; }
{ grep -e ' DIFFERENT' "$scratch/log" || true; } > "$scratch/got"
key < "$scratch/got" > "$scratch/got.keys"
{ tr -d '\r' < corpus/community-tests.txt | grep -v -e '^#' -e '^$' || true; } | key > "$scratch/want.keys"
if ! diff -u "$scratch/want.keys" "$scratch/got.keys"; then
    echo "community-tests: results differ from corpus/community-tests.txt (- listed, + found); the lines found:" >&2
    cat "$scratch/got" >&2
    exit 1
fi
