# Reproducible builds

## Host and RISC-V

Use Rust/Cargo 1.100.1, rustfmt, Clippy, and the
`riscv32imafc-unknown-none-elf` target (root rust-toolchain.toml).
Both Cargo.lock files remain unchanged. The generic default crate is no_std
and requires no ESP toolchain.

## ESP32-S3 (Linux x86_64)

The known-good Espressif Rust release is **1.97.0.0** (rustc commit
`8ea53bcd7257011cbf96f6398551bdc650b04334`, Cargo commit
`c980f4866`). GNU Xtensa GCC **16.1.0**, binutils/ld **2.46**,
crosstool-NG `esp-16.1.0_20260609`. LLVM version 21.1.3.
Espressif 1.100.0.0 historically failed an esp-hal l32r relocation;
do not silently upgrade the compiler or HAL to work around it.

From a clean checkout, with rustup, curl, tar, sha256sum and Python 3:

```sh
scripts/install-xtensa.sh "$HOME/tmc25-esp"
export PATH="$HOME/tmc25-esp/xtensa-esp-elf/bin:$PATH"
scripts/check-xtensa.sh
```

The installer pins release URLs and verifies all three SHA-256 digests
before installation; it links the installed toolchain as `esp`.
Use a fresh install location. An optional second argument is a directory
with the same release archives named rust.tar.xz, src.tar.xz, gcc.tar.xz.
Other host operating systems require a separately qualified installation.
If an existing `esp` alias is in use, inspect it before relinking.
The build script verifies rustc, Cargo and GCC/ld versions, builds all
ordinary binaries and every historical UART/qualification configuration,
and checks the reported executable names and ELF architecture. The
qualification executables must appear only with uart-qualification.
No flash or hardware is required.

For individual builds, run from examples/esp32-s3:

```sh
cargo +esp build --release --locked --bin basic
cargo +esp build --release --locked --bin tmc2209-s3-probe
```

The default example remains basic; the probe must always be selected
explicitly. Existing linker RWX warnings are historical; they are not a
successful-link criterion by themselves.

## Cargo distribution

Run `scripts/check-package.sh` from the repository root. This verifies
a locally generated archive in a temporary directory outside the Git
checkout, tests debug/release, documents and builds RISC-V, and builds a
minimal no_std path-dependency consumer. No registry upload occurs.

The Cargo manifest includes the crate sources, lockfile, README, relevant
documentation, MIT license, changelog and autonomous tests. It excludes historical qualification
reports/captures, CI files and nested ESP32-S3 package; the latter remains
available in the repository. Seven repository-only test files exercise
the actual example implementation, including its profiles; they remain
part of normal root cargo test and strict Clippy. The UART request parser
tests are autonomous and remain in the archive; example-specific timing
checks are in uart_request_profiles.rs. The independent four-node
M13/M14 regression is included in both suites.

Reproducibility means pinned sources, dependency locks and compiler
versions with equivalent test and linking results. Bit-for-bit ELF
identity is not guaranteed (absolute paths, debug information and build
metadata can affect binary digests). No publication settings are changed. See the [separate release procedure](release.md).
