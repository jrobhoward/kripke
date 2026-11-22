#!/usr/bin/env bash
# Regenerate kripke-sany's test fixtures: SANY's XML export of each model in
# tests/specs/, written to crates/kripke-sany/tests/fixtures/<Name>.xml.
# Run after changing a model there, or when moving to a new tla2tools.jar
# (and update docs/REFERENCES.md's oracle versions with it).
#
# Usage: scripts/sany-fixtures.sh [NAME...]     (default: every model)
# Needs java and tla2tools.jar: KRIPKE_TLC_JAR names the jar.

set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"

jar=${KRIPKE_TLC_JAR:?set KRIPKE_TLC_JAR to tla2tools.jar}
out=crates/kripke-sany/tests/fixtures
mkdir -p "$out"

if [ "$#" -eq 0 ]; then
    set -- $(cd tests/specs && ls *.tla | sed 's/\.tla$//')
fi

for name in "$@"; do
    (cd tests/specs && java -cp "$jar" tla2sany.xml.XMLExporter -o -t "$name.tla") > "$out/$name.xml"
    echo "$out/$name.xml: $(wc -c < "$out/$name.xml") bytes"
done
