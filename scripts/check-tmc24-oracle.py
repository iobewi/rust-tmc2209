#!/usr/bin/env python3
"""Replay M13/M14 only in disposable source copies; never mutate checkout."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
# Mutations specified in TMC-24 independent qualification section 4.
mutations = {
    "M13": (
        "Some(self.shadows[usize::from(address.get())][slot].snapshot(self.epoch))",
        "Some(self.shadows[usize::from(address.get() & 1)][slot].snapshot(self.epoch))",
        "value: 264",
    ),
    "M14": (
        "self.shadows = [[StoredShadow::EMPTY; 24]; 4];",
        "for node in &mut self.shadows[..3] { *node = [StoredShadow::EMPTY; 24]; }",
        "requested: Some(265)",
    ),
}
with tempfile.TemporaryDirectory() as work:
    for name, (original, mutated, expected) in mutations.items():
        dest = Path(work) / name
        dest.mkdir()
        for file in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "README.md"):
            shutil.copy2(root / file, dest / file)
        shutil.copytree(root / "src", dest / "src")
        (dest / "tests").mkdir()
        shutil.copy2(root / "tests/independent_tmc24.rs", dest / "tests")
        bus = dest / "src/bus.rs"
        source = bus.read_text()
        assert source.count(original) == 1, name
        bus.write_text(source.replace(original, mutated))
        result = subprocess.run(
            ["cargo", "test", "--locked", "--test", "independent_tmc24",
             "--", "--nocapture"],
            cwd=dest, capture_output=True, text=True,
            env={**os.environ, "CARGO_TARGET_DIR": str(dest / "target"),
                 "RUSTUP_TOOLCHAIN": "1.100.1"},
        )
        output = result.stdout + result.stderr
        print(output)
        assert result.returncode == 101 and "test result: FAILED" in output, name
        assert "assertion `left == right` failed" in output and expected in output, name
        print(name, "DETECTED by original four-node oracle")
