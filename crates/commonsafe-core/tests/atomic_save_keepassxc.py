"""Read the standalone save example's installed vault and recovery copy in KeePassXC."""

import os
import shutil
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def password(cli, path):
    result = subprocess.run(
        [cli, "export", "-q", path],
        input=b"commonsafe-test\n",
        stdout=subprocess.PIPE,
        check=True,
    )
    tree = ET.fromstring(result.stdout)
    group = tree.find("./Root/Group/Group[Name='Synthetic']/Group[Name='Nested']")
    if group is None:
        raise AssertionError("Synthetic vault group is missing.")
    for entry in group.findall("Entry"):
        if entry.findtext("String[Key='Title']/Value") == "Interop":
            return entry.findtext("String[Key='Password']/Value")
    raise AssertionError("Synthetic vault entry is missing.")


def main():
    cli = os.environ.get("KEEPASSXC_CLI") or shutil.which("keepassxc-cli")
    if not cli:
        raise SystemExit(
            "KeePassXC CLI is unavailable. Set KEEPASSXC_CLI to its executable path."
        )

    run = subprocess.run(
        [
            "cargo",
            "run",
            "--locked",
            "--features",
            "synthetic-editor",
            "--example",
            "atomic_save",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    try:
        paths = dict(line.split("=", 1) for line in run.stdout.splitlines())
    except ValueError:
        if run.returncode:
            raise SystemExit(run.stderr) from None
        raise
    try:
        if run.returncode:
            raise SystemExit(run.stderr)
        vault, backup = Path(paths["vault"]), Path(paths["backup"])
        original = (ROOT / "fixtures" / "interop.kdbx").read_bytes()
        if backup.read_bytes() != original:
            raise AssertionError(
                "Recovery ciphertext differs from the original fixture."
            )
        if (password(cli, vault), password(cli, backup)) != (
            "synthetic-after",
            "synthetic-before",
        ):
            raise AssertionError(
                "KeePassXC did not read the expected synthetic passwords."
            )
        print(
            "KeePassXC read the edited vault and its byte-identical encrypted recovery copy."
        )
    finally:
        # The executable creates a unique private directory and accepts no caller paths.
        if "workspace" in paths:
            work = Path(paths["workspace"])
            if work.parent == Path("/private/tmp") and work.name.startswith(
                "commonsafe-atomic-save."
            ):
                shutil.rmtree(work)


if __name__ == "__main__":
    main()
