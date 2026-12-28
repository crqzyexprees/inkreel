#!/bin/bash
# Build dist/inkreel-engine.jar from the pinned Suwayomi-Server jar (crates/runner/src/runtime.rs).
# usage: engine/build.sh <path to Suwayomi-Server jar>     needs a JDK 21+ (javac)
set -euo pipefail
cd "$(dirname "$0")"; SUWA=$1
rm -rf out dist; mkdir -p out dist
javac --release 21 -nowarn -cp "$SUWA" -d out src/Engine.java src/Replay.java src/eu/kanade/tachiyomi/network/NetworkHelper.java
python3 trim.py "$SUWA" dist/inkreel-engine.jar out
