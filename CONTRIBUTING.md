# Contributing

Open an issue or draft pull request describing the defect or improvement,
the target and expected behavior. Keep the generic core no_std,
allocation-free, independent of HAL dependencies by default, and free of
unsafe code. Retain checked integer bounds and public error contracts.
Provide an independent regression reproducer for fixes and use explicit
units. Preserve qualification history and avoid unrelated changes.

Use [pinned tools and reproducible commands](docs/reproducible-builds.md).
Run formatting, strict Clippy, debug/release tests, strict rustdoc and
RISC-V builds. For ESP32-S3 changes run the pinned Xtensa matrix; a successful
build does not authorize flashing or movement. Do not weaken existing CI.

Contributions are intended for release under the MIT license. Submit only
material you have the right to redistribute and identify third-party
material and applicable notices. Do not upload proprietary datasheets,
credentials, personal identifiers or unrelated laboratory captures.

Keep publication disabled in Cargo. Hardware validation, merging and
registry publication are separate maintainer decisions.
