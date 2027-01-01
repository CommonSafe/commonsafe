#!/bin/sh
# Require the pinned ShellCheck and actionlint versions locally and in CI.
set -eu
cd "$(dirname "$0")/.."
shellcheck_path=$(command -v shellcheck)
actionlint_path=$(command -v actionlint)
shellcheck_version=$("$shellcheck_path" --version | awk '/^version:/ {print $2}')
actionlint_version=$("$actionlint_path" -version | sed -n '1p')
if [ "$shellcheck_version" != 0.12.0 ] || [ "$actionlint_version" != 1.7.12 ]; then
    printf 'Require ShellCheck 0.12.0 and actionlint 1.7.12.\n' >&2
    exit 1
fi
git ls-files -z '*.sh' | xargs -0 "$shellcheck_path" --severity=style
"$actionlint_path" -no-color -shellcheck "$shellcheck_path"
