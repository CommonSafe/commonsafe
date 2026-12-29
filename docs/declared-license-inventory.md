# Declared Rust package license inventory

Run from the repository root with Bash, the pinned Rust toolchain, `jq`, and an
existing Cargo cache. Record the full Git revision alongside the report. Cargo
reads the resolved package metadata without building or running packages. The
command stops if the cache or lockfile cannot support offline resolution.

```bash
set -o pipefail
rustup run 1.100.0 cargo metadata --offline --locked --all-features --format-version 1 |
  jq -ers '
    if length == 1 then .[0].packages else error("expected one Cargo metadata document") end
    | if type != "array" or length == 0 then error("expected a nonempty package list") else . end
    | map(
        if (.name | type == "string" and length > 0) and (.version | type == "string" and length > 0)
        then [
          .name,
          .version,
          (.license // "" | if . == "" then "unknown" else . end),
          (if (.license_file // "") == "" then "no" else "yes" end)
        ]
        else error("package name or version missing")
        end
      )
    | sort
    | (["name", "version", "declared_license", "license_file_declared"], .[])
    | @tsv
  '
```

The output keeps separate rows for different versions and sorts them by name
and version text. `unknown` means there is no declared license expression.
A `yes` in the last column means Cargo reported a license file reference. The
report does not open that file or interpret the expression. Treat a nonzero
command exit as an incomplete inventory.

Use the report alongside the [third-party notices](../THIRD_PARTY_NOTICES.md)
and [contribution guide](../CONTRIBUTING.md). The all-features Cargo package list
can include test or platform dependencies absent from a particular release.
Before distribution, identify the components actually included in each package,
including native components, and review the notices and source references that
accompany that artifact. Declared metadata alone does not establish clearance
for distribution.
