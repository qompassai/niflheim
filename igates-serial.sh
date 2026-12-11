#!/bin/bash
WT=/home/phaedrus/.local/share/pax/niflheim-integrate-20261210
cd "$WT" || exit 97
export CARGO_TARGET_DIR=/home/phaedrus/.GH/Qompass/niflheim/target
LOG="$WT/igates-serial.log"
{
echo "##### SERIAL TEST $(date -Is) HEAD=$(git rev-parse --short HEAD)"
cargo test --locked -- --test-threads=1
echo "SERIAL TEST rc=$?"
} >> "$LOG" 2>&1
grep -aE "test result:|SERIAL TEST rc=" "$LOG"
