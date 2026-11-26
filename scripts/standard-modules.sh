#!/usr/bin/env bash
# Copy TLC's standard modules (Naturals, Sequences, TLC, ...) out of
# tla2tools.jar into crates/kripke-syntax/standard-modules/. kripke-syntax's
# string order reads their tokens as SANY does (docs/DESIGN.md, "TLC's string order, reproduced"), so they must be
# the files of the jar whose results kripke matches; rerun this, and update
# docs/REFERENCES.md's oracle versions, when moving to a new jar.
#
# Usage: scripts/standard-modules.sh     (KRIPKE_TLC_JAR names the jar)

set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"

jar=${KRIPKE_TLC_JAR:?set KRIPKE_TLC_JAR to tla2tools.jar}
out=crates/kripke-syntax/standard-modules
mkdir -p "$out"
for name in Bags FiniteSets Integers Json Naturals Randomization RealTime Reals Sequences TLC TLCExt Toolbox; do
    unzip -p "$jar" "tla2sany/StandardModules/$name.tla" > "$out/$name.tla"
done
ls -l "$out"
