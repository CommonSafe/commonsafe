#!/bin/sh
# Run the macOS release suite with the provisioned independent fixture reader.
set -eu

fixture_python=${1:?Pass the Python 3.13.9 fixture interpreter}
unset PYTHONPATH
export PYTHONDONTWRITEBYTECODE=1
for kind in AUTH_MIGRATION BROWSER MERGE IMPORT XLSX ROTATION; do
    export "COMMONSAFE_${kind}_FIXTURE_PYTHON=$fixture_python"
done
exec rustup run 1.100.0 cargo test --release --locked --all-targets --all-features
