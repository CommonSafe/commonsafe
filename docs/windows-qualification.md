# Local Windows qualification prototype

This local-only prototype combines the existing ordinary Windows Rust lint and native x64 Release build/test commands into a single entrypoint. It is not an active CI workflow and does not replace any existing gate. Prepare the pinned Rust 1.100.0 with Clippy and Visual Studio 17 2022 x64 CMake generator before use.

Run `./ci/check-windows-qualification.ps1` in an isolated checkout. It performs both Rust lint checks, native Release configure/build, existing CTest cases, and verifies the two expected artifact files by writing SHA256SUMS.txt. The unit tests for the orchestration (`./ci/test-windows-qualification.ps1`) use fictional command stubs only; they confirm failure stops the lane and success requires the expected ordinary stages and two artifacts.

The existing mandatory dependency audit, interactive launch smoke, and any release/Debug/NTFS qualification remain outside this local ordinary benchmark. They are not waived or represented as passed. No GitHub workflow, rule, or check contract was changed.

## Measurements

Same baseline source, local Windows PC, Visual Studio 2022 MSVC 19.44, CMake 3.29.0-rc2, Rust 1.100.0. Baseline separate ordinary commands: 20.42s strict all-target lint, 1.46s production lint, 4.25s configure, 32.65s build, 0.63s actual CTest; sum 59.41s. Combined prototype: 51.47s wall, 15.07s all-target lint, 1.43s production lint, 2.94s configure, 30.93s build, 0.57s test. Both fresh build directories, but candidate used warmed dependency archives; the difference is not proven savings under identical conditions. Both strict lint checks passed; the same three CTest identities passed; both artifact hashes independently verified. Full hosted lane equivalence, queue savings, and release qualification remain to be measured.
