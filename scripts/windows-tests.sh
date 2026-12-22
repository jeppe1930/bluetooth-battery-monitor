#!/usr/bin/env bash
# Bygger testerna som kräver Windows till target/windows-tests/, så att de kan köras på en dator utan Rust.
# (Logiktesterna i tests/logic.rs körs av build.sh.)
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."

out=target/windows-tests
rm -rf "$out"
mkdir -p "$out"
cargo test --locked --target x86_64-pc-windows-gnu --lib --test windows --no-run --message-format=json |
  jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable != null)
         | "\(.target.name)\t\(.executable)"' |
  while IFS=$'\t' read -r name exe; do
    cp "$exe" "$out/$name.exe"
  done
ls "$out"
test "$(ls "$out" | wc -l)" = 2
