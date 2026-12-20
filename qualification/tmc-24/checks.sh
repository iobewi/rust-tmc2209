#!/usr/bin/env bash
# Run from repository root with stable Rust 1.100.1 and +esp 1.97.0.0,
# RISC-V target and ESP GNU linker available on PATH. No target execution.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.1
run() { printf '\n=== %s\n' "$*"; "$@"; printf 'PASS %s\n' "$*"; }
run git diff --check
run git rev-parse HEAD
run rustc -Vv
run cargo -V
run cargo tree --locked
run cargo fmt --all --check
run cargo clippy --locked --all-targets -- -D warnings
run cargo test --locked
run cargo test --release --locked
run cargo check --release --locked --target riscv32imafc-unknown-none-elf
run cargo build --release --locked --target riscv32imafc-unknown-none-elf
run env RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps
run rustc +esp -Vv
run xtensa-esp32s3-elf-gcc --version
for feature in esp32s3 uart-qualification; do
  run cargo +esp clippy --release --locked --target xtensa-esp32s3-none-elf -Zbuild-std=core --features "$feature" --lib -- -D warnings
done
cd examples/esp32-s3
run cargo +1.100.1 fmt --all --check
run cargo +1.100.1 metadata --locked --format-version 1 >/dev/null
run cargo +esp clippy --release --locked --bins -- -D warnings
run cargo +esp build --release --locked --bins
run cargo +esp build --release --locked --bin basic
for feature in uart-bench uart-57600 uart-115200 uart-230400 uart-460800 uart-production uart-production-soak uart-production-recovery uart-production-motion uart-qualification; do
  run cargo +esp clippy --release --locked --features "$feature" --bins -- -D warnings
  run cargo +esp build --release --locked --features "$feature" --bins
done
