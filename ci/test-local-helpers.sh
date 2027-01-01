#!/bin/sh
# Run the standalone, fictional tests for the local CI helpers.
set -eu
cd "$(dirname "$0")/.."

failed=0
for suite in \
    ci/test-build-codeql-swift.py \
    ci/test-contributor-doc-links.py \
    ci/test-compare-local-clippy.py \
    ci/test-release-evidence-matrix.py
do
    printf '\n%s\n' "$suite"
    python3 -B "$suite" || failed=1
done
exit "$failed"
