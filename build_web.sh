#!/bin/bash
# Build the PedCode viewer for the browser and copy it into iNotes static files.
# Needs: rustup with the wasm32-unknown-unknown target, and trunk (brew install trunk).
# Run after any change under crates/, then commit static/family_pedigree/.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/../../static/family_pedigree"

# Homebrew's cargo has no wasm target; use the rustup toolchain.
export PATH="$(dirname "$(rustup which cargo)"):$PATH"

# Smaller download; these settings apply to this build only.
export CARGO_PROFILE_RELEASE_OPT_LEVEL=s
export CARGO_PROFILE_RELEASE_LTO=true
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1

# The AI skill is built into the viewer: zip it from the current SKILL.md first.
(cd "$here/skill" && rm -f pedcode-pedigree.zip && zip -q -X -r pedcode-pedigree.zip pedcode-pedigree)

cd "$here/crates/pedcode-viewer"
trunk build --release --filehash false --dist "$here/target/web"

# Inside iNotes, copy the result into its static files; elsewhere it stays in target/web.
if [ -d "$here/../../static" ]; then
  mkdir -p "$out"
  cp "$here/target/web/pedcode-viewer.js" "$out/pedcode_viewer.js"
  cp "$here/target/web/pedcode-viewer_bg.wasm" "$out/pedcode_viewer_bg.wasm"
  ls -lh "$out"
else
  ls -lh "$here/target/web"
fi
