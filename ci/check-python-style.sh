#!/bin/sh
# Check first-party Python sources. On Linux x86_64 install with:
# python -m pip install --require-hashes --only-binary=:all: -r ci/requirements-linux-lint.txt
set -eu
cd "$(dirname "$0")/.."
if [ "$(ruff --version)" != 'ruff 0.17.8' ]; then
    printf 'Require Ruff 0.17.8.\n' >&2
    exit 1
fi
# Include tracked and new source files; omit only upstream vendor and ignored build output.
files=$(mktemp "${TMPDIR:-/tmp}/commonsafe-python-style.XXXXXXXX")
trap 'rm -f "$files"' EXIT
git ls-files -z --cached --others --exclude-standard -- '*.py' ':!vendor/**' > "$files"
test -s "$files"
xargs -0 ruff check --config ci/ruff.toml --no-respect-gitignore < "$files"
xargs -0 ruff format --config ci/ruff.toml --no-respect-gitignore --check < "$files"
