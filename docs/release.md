# First release procedure (not executed)

The initial release is still unpublished; retain `publish = false` until separately authorized.

1. Review the [qualification summary](qualification.md), verify the exact
   release candidate, license and distribution rights, documentation and
   standalone package checks. Obtain maintainer approval.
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

Registry uploads cannot be replaced in place. Do not distribute proprietary
reference documents or compiled firmware without verifying the applicable
third-party licensing and notice obligations.
