# First release procedure (not executed)

TMC-26 prepares the first release but must retain `publish = false`.

1. Independently qualify TMC-26 on the exact candidate; resolve license,
   rights, metadata, documentation and archived package checks, and record
   the final audit dispositions. Obtain maintainer approval and merge.
2. Obtain separate explicit authorization to publish. Verify the crate
   name against the registry API/index, package version, dependency
   licensing and distribution rights. Review the exact public contents;
   do not publish private qualification evidence or nested example packages.
3. Only in that release mandate remove the root publication prohibition,
   retaining `publish = false` for the nested example package. Run all pinned
   host/RISC-V/Xtensa/standalone package controls and verify the clean diff.
4. With the verified release candidate perform a Cargo publish dry-run,
   inspect the exact archive and normalized manifest; obtain final approval
   before issuing a real registry publication command.
5. Publish the exact approved 0.1.0 archive, then create v0.1.0 and GitHub
   release with the tested commit and release notes. Check registry and
   docs.rs, then build/test an independent consumer using the actual
   registry dependency. Record results; never overwrite a release.

No publication, registration, tag, release or workflow activation has
occurred under TMC-26. Registry uploads cannot be replaced in place.
