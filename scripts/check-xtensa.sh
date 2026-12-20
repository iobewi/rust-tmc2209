#!/usr/bin/env bash
# Compile and link only. No target execution, flash, or hardware.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
rustc +esp -Vv | tee /dev/stderr | grep -Fx 'commit-hash: 8ea53bcd7257011cbf96f6398551bdc650b04334'
rustc +esp -V | grep -F '(1.97.0.0)'
cargo +esp -V | grep -F '(1.97.0.0)'
xtensa-esp32s3-elf-gcc --version | tee /dev/stderr | grep -F 'esp-16.1.0_20260609'
xtensa-esp32s3-elf-ld --version | tee /dev/stderr | grep -F 'esp-16.1.0_20260609'
cargo +esp clippy --release --locked --target xtensa-esp32s3-none-elf -Zbuild-std=core --features esp32s3 --lib -- -D warnings
cargo +esp clippy --release --locked --target xtensa-esp32s3-none-elf -Zbuild-std=core --features uart-qualification --lib -- -D warnings
cd examples/esp32-s3
cargo +1.100.1 fmt --all --check
cargo +1.100.1 metadata --locked --format-version 1 >/dev/null
# Verify actual executable paths from Cargo's machine-readable artifact ledger,
# not stale files present in target/ from a previous feature selection.
ledger="$(mktemp)"
trap 'rm -f "$ledger"' EXIT
ordinary='basic configuration integration motion vibration tmc2209-s3-probe'
build() {
    local expected="$1"
    shift
    cargo +esp build --release --locked --message-format=json-render-diagnostics "$@" > "$ledger"
    python3 - "$ledger" "$expected" <<'PY'
import json, subprocess, sys
expected = set(sys.argv[2].split())
found = {}
for line in open(sys.argv[1]):
    event = json.loads(line)
    if event.get("reason") == "compiler-artifact" and event.get("executable"):
        if event["target"]["kind"] == ["bin"]:
            found[event["target"]["name"]] = event["executable"]
assert set(found) == expected, (expected, found)
for name, path in sorted(found.items()):
    header = subprocess.check_output(["xtensa-esp32s3-elf-readelf", "-h", path], text=True)
    assert "Tensilica Xtensa" in header and "EXEC" in header, (name, header)
    print("Linked Xtensa ELF:", name, path)
PY
}
cargo +esp clippy --release --locked --bins -- -D warnings
build "$ordinary" --bins
build basic --bin basic
build tmc2209-s3-probe --bin tmc2209-s3-probe
for feature in uart-bench uart-57600 uart-115200 uart-230400 uart-460800 uart-production uart-production-soak uart-production-recovery uart-production-motion uart-qualification; do
    echo "=== $feature ==="
    cargo +esp clippy --release --locked --features "$feature" --bins -- -D warnings
    expected="$ordinary"
    if [[ "$feature" == uart-qualification ]]; then
        expected="$ordinary uart_qualification console_qualification overflow_qualification"
    fi
    build "$expected" --features "$feature" --bins
done
