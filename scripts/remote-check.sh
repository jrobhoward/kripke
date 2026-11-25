#!/usr/bin/env bash
# Build and test the working tree on another machine over ssh (ROADMAP B2):
# FreeBSD and Linux on a Raspberry Pi, which have no CI job. The tree is
# copied with rsync (what .gitignore names left out, files gone from the tree
# removed), then the release build, every test, and a search of a million
# states on 1 and 4 workers, the second with a fingerprint table small enough
# to write runs to disk, whose counts must be TLC's.
#
# Usage: scripts/remote-check.sh [--help] TARGET
#   TARGET   an ssh destination (user@host, or a Host of ~/.ssh/config)
# Environment:
#   KRIPKE_REMOTE_DIR         where the tree goes on TARGET (default
#                             kripke-check, under the login's home)
#   KRIPKE_REMOTE_TARGET_DIR  CARGO_TARGET_DIR on TARGET (default DIR/target;
#                             about 3 GB with the tests' builds)
# Needs on TARGET: rsync, a C compiler, and Rust at the workspace's
# rust-version (rustup's cargo in ~/.cargo/bin is found without a login
# shell). Host names and logins belong in local notes or ~/.ssh/config, not
# in this repository.

set -euo pipefail

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ] || [ $# -ne 1 ]; then
    sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
    [ $# -eq 1 ] && exit 0
    exit 2
fi

target=$1
dir=${KRIPKE_REMOTE_DIR:-kripke-check}
target_dir=${KRIPKE_REMOTE_TARGET_DIR:-}

root=$(git rev-parse --show-toplevel)
cd "$root"

echo "remote-check: copying the tree to $dir"
rsync -a --delete --filter=':- .gitignore' --exclude=/.git ./ "$target:$dir/"

# The remote side runs under sh whatever the login shell, so the script
# reads the same on FreeBSD's sh and Linux's.
ssh -o BatchMode=yes "$target" sh -s -- "$dir" "$target_dir" <<'REMOTE'
set -eu
cd "$1"
PATH=$HOME/.cargo/bin:$PATH
export PATH
if [ -n "${2:-}" ]; then
    CARGO_TARGET_DIR=$2
    export CARGO_TARGET_DIR
fi
bin=${CARGO_TARGET_DIR:-target}/release/kripke
case $bin in /*) ;; *) bin=$PWD/$bin ;; esac

echo "remote-check: $(uname -srm), $(cargo --version)"
cargo build --release --locked
cargo test --release --locked --workspace

# A grid of a million states, on one worker and on four with a table of
# about 2^15 slots (on 8 GB) written out as runs on disk.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/Grid.tla" <<'TLA'
---- MODULE Grid ----
EXTENDS Naturals
VARIABLES x, y
Init == x = 0 /\ y = 0
Next == \/ x < 999 /\ x' = x + 1 /\ UNCHANGED y
        \/ y < 999 /\ y' = y + 1 /\ UNCHANGED x
====
TLA
printf 'INIT Init\nNEXT Next\n' > "$work/Grid.cfg"
want="1998001 states generated, 1000000 distinct states found, 0 states left on queue."
for args in "-workers 1" "-workers 4 -fpmem 0.00005"; do
    # shellcheck disable=SC2086
    got=$(cd "$work" && "$bin" $args -deadlock -metadir "$work/m" \
        -config Grid.cfg Grid.tla | grep 'distinct states found')
    rm -rf "$work/m"
    if [ "$got" != "$want" ]; then
        echo "remote-check: Grid with $args: $got (want $want)" >&2
        exit 1
    fi
    echo "remote-check: Grid with $args: $got"
done
echo "remote-check: all passed"
REMOTE
