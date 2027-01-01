# Offline configuration lint

From the repository root, provision a disposable CPython 3.13.9 environment
on Apple Silicon or Linux x86-64. The requirements pin PyPI wheels including
transitive dependencies by SHA-256.

```sh
tools=$(mktemp -d)
python3.13 -m venv "$tools/env"
"$tools/env/bin/python" -m pip install --only-binary=:all: --require-hashes -r ci/requirements-config-lint.txt
"$tools/env/bin/python" -m pip check
```

Run the same read-only check locally or in CI after provisioning.

```sh
"[object Object]/env/bin/python" -I ci/test-config-lint.py
"$tools/env/bin/python" -I ci/check-config.py
```

The checker reads working copies of Git-tracked files, including new files
after staging. Any finding, missing format group or tool failure exits
nonzero. Only the spreadsheet oracle and four XML parts plus the vendored
KeePass manifests and metadata are classified as data or upstream inputs.

- YAML uses two-space indentation, duplicate key and anchor checks,
  whitespace and scalar rules. Workflow YAML accepts the Actions key
  `on`, and XcodeGen accepts `YES` and `NO`. Script blocks and URLs have
  no YAML line limit. Run actionlint separately for workflow semantics.
- TOML includes Cargo.lock. JSON rejects duplicate keys and nonstandard
  constants. XML checks well-formedness and Xcode document roots. These
  parsers do not validate project schemas or OpenStep project.pbxproj files.
- CMake lint uses four spaces, a 120-column limit and lowercase private
  directory variables. It never configures or builds a target. Keep reviewing
  indentation manually. cmake-lint 0.6.13 reports C0307 for a two-space
  `message()` inside `if()` but can miss the same statement at column zero.
  All lint codes, including C0307 and C0113, remain enabled.
