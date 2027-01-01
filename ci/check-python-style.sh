#!/bin/sh
# Check CI helpers and the Apple layout helper. On Linux x86_64 install with:
# python -m pip install --require-hashes --only-binary=:all: -r ci/requirements-linux-lint.txt
set -eu
cd "$(dirname "$0")/.."
if [ "$(ruff --version)" != 'ruff 0.17.8' ]; then
    printf 'Require Ruff 0.17.8.\n' >&2
    exit 1
fi
ruff check --config ci/ruff.toml --no-respect-gitignore ci apple/scripts/layout-coverage.py
ruff format --config ci/ruff.toml --no-respect-gitignore --check ci apple/scripts/layout-coverage.py
