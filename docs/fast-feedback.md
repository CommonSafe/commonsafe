# Local fast-feedback candidate

Run from a clean local checkout with pinned Rust 1.100.0 and the existing
Cargo registry dependencies already available offline. Supply the exact
base commit used by the normal lint suppression guard.

```sh
./ci/check-fast-feedback.sh quick BASE_SHA
./ci/check-fast-feedback.sh portable BASE_SHA
python3 -B ci/test-fast-feedback.py
```

- `quick` runs formatting, the existing helper and contributor link checks,
  the suppression guard and its tests, and workspace lint inheritance.
- `portable` runs the quick stage, then both strict Rust Clippy invocations
  and the unfiltered locked release regression suite. Set
  `COMMONSAFE_FIXTURE_PYTHON` to the absolute Python executable in an
  existing Python 3.13.9 fixture environment provisioned from the repository's
  pinned wheel hashes for that OS. It is passed to all six independent
  fictional fixture reader hooks. The entrypoint does not download or
  provision dependencies.

The script reports each executed check and stops at the first failure
with that check's exit status. A missing tool or fixture environment fails
the selected stage. Use an isolated Cargo target directory to measure the
cold case and report warm runs separately. On Linux, qualify the exact test
names, ignored cases, platform and feature selection, and execution of all
six independent reader hooks against the current Apple run before proposing
any migration. Benchmarks on macOS apply only to that host. This prototype
is local and does not change platform, release, or scanner requirements.
