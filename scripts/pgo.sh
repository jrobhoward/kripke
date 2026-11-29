#!/usr/bin/env bash
# Build the kripke binary with profile-guided optimization (ROADMAP E4):
# an instrumented release build, runs of it on a training set of models,
# their profiles merged with llvm-profdata, then a release build that uses
# them. The training set is models of tlaplus/Examples, and leaves out
# those BASELINE.md times, so that a measured gain is not a model's own.
# One model runs with the set of seen states and the queue kept small, so
# that the code a long run spends its time on past memory is trained too:
# fingerprint runs written, merged and looked up, queue blocks on disk.
# The trace log stays in memory (it goes to disk past 4 million states).
#
# Usage: scripts/pgo.sh [--help]
# Needs: KRIPKE_CORPUS_EXAMPLES (a tlaplus/Examples checkout), and
#        llvm-profdata: rustup component add llvm-tools
#        (KRIPKE_TLA_LIBRARY as for the kripke command, if a model needs it).
# Writes: target/pgo/ (the build directories and profiles); the binary is
#         target/pgo/use/release/kripke.

set -euo pipefail

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
fi

root=$(git rev-parse --show-toplevel)
cd "$root"

examples=${KRIPKE_CORPUS_EXAMPLES:?set KRIPKE_CORPUS_EXAMPLES to a tlaplus/Examples checkout}/specifications

sysroot=$(rustc --print sysroot)
profdata=$(find "$sysroot" -name llvm-profdata -type f | head -1)
if [ -z "$profdata" ]; then
    echo "pgo: no llvm-profdata; run: rustup component add llvm-tools" >&2
    exit 1
fi

out=$root/target/pgo
data=$out/data
rm -rf "$data"
mkdir -p "$data"

echo "pgo: the instrumented build"
RUSTFLAGS="-Cprofile-generate=$data" \
    cargo build --release -p kripke --target-dir "$out/gen"
gen=$out/gen/release/kripke

# Each training model for at most 60 s on 4 workers: directory, .cfg,
# .tla and options.
train() {
    local dir=$1 cfg=$2 tla=$3
    shift 3
    if [ ! -f "$dir/$cfg" ]; then
        echo "pgo: skipped $dir/$cfg (not found)"
        return
    fi
    (cd "$dir" && timeout 60 "$gen" -workers 4 "$@" -metadir "$data/meta" -config "$cfg" "$tla" > /dev/null 2>&1) || true
    echo "pgo: trained on $cfg"
}
train "$examples/CheckpointCoordination" MCCheckpointCoordination.cfg MCCheckpointCoordination.tla
train "$examples/ewd998" EWD998PCal.cfg EWD998PCal.tla
train "$examples/LoopInvariance" MCQuicksort.cfg MCQuicksort.tla
train "$examples/YoYo" YoYoAllGraphs.cfg YoYoAllGraphs.tla
train "$examples/KeyValueStore" MCKVsnap.cfg MCKVsnap.tla
train "$examples/Paxos" MCVoting.cfg MCVoting.tla
train "$examples/MultiCarElevator" ElevatorLivenessMedium.cfg Elevator.tla
train "$examples/tcp" MCtcp.cfg MCtcp.tla
train "$examples/glowingRaccoon" product.cfg product.tla
train "$examples/GermanProtocol" MCGermanControl.cfg MCGermanControl.tla
train "$examples/SimplifiedFastPaxos" FastPaxos.cfg FastPaxos.tla
train "$examples/Paxos" MCPaxos.cfg MCPaxos.tla
train "$examples/FlashProtocol" MCFlashWithMutex.cfg MCFlashWithMutex.tla
train "$examples/braf" BufferedRandomAccessFile.cfg BufferedRandomAccessFile.tla
# Past memory: 1.3 million distinct states, each generated about 13 times.
# A table of 2^16 slots on 62 GB (2^14 on 16 GB) writes a fingerprint run
# every 49,000 states and merges them four at a time; every queue block
# goes to disk. Last, as it leaves its runs in the directory.
train "$examples/transaction_commit" PaxosCommit.cfg PaxosCommit.tla -fpmem 0.00001 -queuemem 0
rm -rf "$data/meta"

echo "pgo: merging the profiles"
"$profdata" merge -o "$out/merged.profdata" "$data"

echo "pgo: the optimized build"
RUSTFLAGS="-Cprofile-use=$out/merged.profdata" \
    cargo build --release -p kripke --target-dir "$out/use"
echo "pgo: $out/use/release/kripke"
