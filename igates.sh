#!/bin/bash
# Integration gates for the niflheim integrate worktree. Runs the full gate set
# on the CURRENT tree state; verdict appended to igates.log, rc in igates.rc.
WT=/home/phaedrus/.local/share/pax/niflheim-integrate-20261210
cd "$WT" || exit 97
export CARGO_TARGET_DIR=/home/phaedrus/.GH/Qompass/niflheim/target
LOG="$WT/igates.log"
LABEL="${1:-step}"
{
echo "##### IGATES $LABEL $(date -Is) HEAD=$(git rev-parse --short HEAD)"
echo "=== cargo fmt --check ==="; cargo fmt --check; echo "FMT rc=$?"
echo "=== cargo clippy ==="; cargo clippy --locked --all-targets -- -D warnings; echo "CLIPPY rc=$?"
echo "=== cargo test ==="; cargo test --locked; echo "TEST rc=$?"
echo "=== cargo check --release ==="; cargo check --release --locked; echo "RELEASE rc=$?"
if [ -f flake.nix ]; then echo "=== nix flake check ==="; nix flake check 2>&1 | tail -20; echo "FLAKE rc=${PIPESTATUS[0]}"; else echo "=== nix flake check === (no flake.nix, skipped)"; echo "FLAKE rc=skip"; fi
echo "##### IGATES $LABEL DONE"
} >> "$LOG" 2>&1
grep -E "rc=" "$LOG" | tail -5
