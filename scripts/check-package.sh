#!/usr/bin/env bash
# Run from a clean Git checkout. Never publish or modify the manifest.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
root="$PWD"
export RUSTUP_TOOLCHAIN=1.100.1
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
test -z "$(git status --porcelain)"
grep -Fx 'publish = false' Cargo.toml
cargo package --list --locked | tee "$work/package-list.txt"
# Cargo package verifies a library build, not its integration tests.
cargo package --locked --target-dir "$work/package-target"
archive="$work/package-target/package/rust-tmc2209-0.1.0.crate"
mkdir "$work/extracted"
tar -xf "$archive" -C "$work/extracted"
cd "$work/extracted/rust-tmc2209-0.1.0"
if git rev-parse --is-inside-work-tree 2>/dev/null; then
    echo "Package tests must run outside any Git worktree" >&2
    exit 1
fi
test ! -e examples/esp32-s3
test ! -e qualification
test -f README.md
test -f LICENSE
test -f CHANGELOG.md
cmp LICENSE "$root/LICENSE"
grep -Fx 'license = "MIT"' Cargo.toml
test -f docs/usage.md
test -f tests/independent_tmc24.rs
test -f tests/uart_request.rs
test ! -e tests/uart_request_profiles.rs
grep -Fx 'publish = false' Cargo.toml
# Do not inherit a shared target directory or checkout-specific configuration.
unset CARGO_TARGET_DIR
export CARGO_TARGET_DIR="$work/archive-target"
cargo tree --locked
cargo test --locked
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
cargo build --release --locked --target riscv32imafc-unknown-none-elf
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
mkdir -p "$work/consumer/src"
cat > "$work/consumer/Cargo.toml" <<'MANIFEST'
[package]
name = "tmc25-consumer"
version = "0.1.0"
edition = "2021"
publish = false

[dependencies]
rust-tmc2209 = { path = "../extracted/rust-tmc2209-0.1.0" }
MANIFEST
# Keep dependency resolutions aligned with the archive; this is a new root
# package, so Cargo must add its package and path dependency to the lock.
cp Cargo.lock "$work/consumer/Cargo.lock"
cat > "$work/consumer/src/lib.rs" <<'RUST'
#![no_std]
pub fn address() -> rust_tmc2209::address::Address {
    rust_tmc2209::address::Address::new(3).unwrap()
}
RUST
# Compile the actual Markdown Rust snippets as independent modules of
# the no_std consumer; never execute the example against hardware.
awk '
  /^```rust$/ { n++; active=1; print "#[allow(dead_code)] mod snippet_" n " {"; next }
  /^```$/ && active { active=0; print "}"; next }
  active { print }
  END { if (active || n == 0) exit 1 }
' docs/usage.md >> "$work/consumer/src/lib.rs"
cd "$work/consumer"
cargo check --offline
cargo check --locked
cargo check --locked --target riscv32imafc-unknown-none-elf
cd "$root"
test -z "$(git status --porcelain)"
