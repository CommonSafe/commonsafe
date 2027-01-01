"""Offline, read-only checks of tracked configuration. Run from the repo root."""

import json
import os
import subprocess
import sys
import tomllib
import xml.etree.ElementTree as ET
from collections import defaultdict
from importlib.metadata import version
from pathlib import Path

import yaml
from yamllint import linter
from yamllint.config import YamlLintConfig

WORKFLOWS = Path(".github/workflows")
XML_ROOTS = {".xcscheme": "Scheme", ".xcworkspacedata": "Workspace", ".plist": "plist"}
# Data inputs and upstream metadata, never first-party build configuration.
EXTERNAL = {
    Path("fixtures/spreadsheet-import/expected.json"),
    Path("vendor/keepass/.cargo_vcs_info.json"),
    Path("vendor/keepass/Cargo.toml"),
    Path("vendor/keepass/Cargo.lock"),
    *(
        Path(f"fixtures/spreadsheet-import/xlsx-parts/{name}.xml")
        for name in ("family", "other", "shared", "styles")
    ),
}


def unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON key")
    return result


def reject_constant(value):
    raise ValueError(f"invalid JSON constant {value}")


def check_yaml(path):
    rules = yaml.safe_load(Path("ci/config-lint.yml").read_text(encoding="utf-8"))
    allowed = rules["rules"]["truthy"]["allowed-values"]
    if path.parent == WORKFLOWS:
        allowed.append("on")
    if path == Path("apple/project.yml"):
        allowed.extend(["YES", "NO"])
    config = YamlLintConfig(yaml.safe_dump(rules))
    source = path.read_text(encoding="utf-8", newline="")
    problems = list(linter.run(source, config))
    for problem in problems:
        print(f"{path}:{problem}")
    if problems:
        raise ValueError("YAML lint failed")


def check_json(path):
    return json.loads(
        path.read_text(encoding="utf-8"),
        object_pairs_hook=unique_object,
        parse_constant=reject_constant,
    )


def check_xml(path):
    root = ET.parse(path).getroot()
    expected = XML_ROOTS.get(path.suffix.lower())
    if expected and root.tag != expected:
        raise ValueError(f"expected {expected} root")


def check_tools():
    if sys.version_info[:3] != (3, 13, 9):
        sys.exit("Use Python 3.13.9")
    for line in Path("ci/requirements-config-lint.txt").read_text().splitlines():
        package, pin = line.split()[0].split("==")
        if version(package) != pin:
            sys.exit(f"Expected {package} {pin}")


def tracked_config_groups():
    files = subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0")
    groups = defaultdict(list)
    for name in filter(None, files):
        path = Path(os.fsdecode(name))
        if path in EXTERNAL:
            continue
        suffix = path.suffix.lower()
        if suffix in {".yml", ".yaml"}:
            groups["YAML"].append(path)
        elif suffix == ".toml" or path.name == "Cargo.lock":
            groups["TOML"].append(path)
        elif suffix == ".json":
            groups["JSON"].append(path)
        elif suffix in XML_ROOTS or suffix == ".xml":
            groups["XML"].append(path)
        elif suffix == ".cmake" or path.name == "CMakeLists.txt":
            groups["CMake"].append(path)

    return groups


def check_group(label, paths, check):
    errors = 0
    for path in paths:
        try:
            if path.is_symlink() or not path.is_file():
                raise ValueError("expected regular file")
            check(path)
        except (
            ValueError,
            OSError,
            ET.ParseError,
            subprocess.CalledProcessError,
        ) as error:
            print(f"{path}: {error}", file=sys.stderr)
            errors += 1
    print(f"{label}: {len(paths) - errors} passed, {errors} failed", flush=True)
    return bool(errors or not paths)


def main():
    check_tools()
    groups = tracked_config_groups()
    checks = {
        "YAML": check_yaml,
        "TOML": lambda p: tomllib.loads(p.read_text(encoding="utf-8")),
        "JSON": check_json,
        "XML": check_xml,
        "CMake": lambda p: subprocess.run(
            [
                sys.executable,
                "-I",
                "-m",
                "cmakelang.lint",
                "-c",
                "ci/config-lint.json",
                "--",
                p,
            ],
            check=True,
        ),
    }
    failed = False
    for label, check in checks.items():
        failed |= check_group(label, groups[label], check)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
