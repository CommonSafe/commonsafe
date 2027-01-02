"""Generate a fresh synthetic corpus. Run from any directory with PyKeePass installed."""

import argparse
import os
import subprocess
from pathlib import Path
from uuid import UUID

from lxml import etree
from pykeepass import PyKeePass

ROOT = Path(__file__).resolve().parents[2]
MASTER = "commonsafe-corpus"


def xc(*args, prompts=1):
    subprocess.run(
        [os.environ.get("KEEPASSXC_CLI", "keepassxc-cli"), *args],
        input=((MASTER + "\n") * prompts).encode(),
        check=True,
        timeout=15,
    )


def save(db, path):
    # The caller always writes into a newly created directory.
    with path.open("x+b") as stream:
        db.save(stream)


def generate_namespaced_fixture(seed, output):
    db = PyKeePass(seed, password=MASTER)
    root = db.tree.find("Root")
    meta = db.tree.find("Meta")
    group = root.xpath(".//Group[Name='深い']")[0]
    entry = group.xpath("Entry[String[Key='UserName']/Value=' first <user> ']")[0]
    namespace = "urn:commonsafe:synthetic-extension"
    for label, parent in (
        ("file", meta.getparent()),
        ("meta", meta),
        ("root", root),
        ("group-times", group.find("Times")),
        ("entry", entry),
        ("history", entry.find("History/Entry")),
        ("custom-data", meta.find("CustomData/Item")),
    ):
        extension = etree.SubElement(
            parent, f"{{{namespace}}}Extension", nsmap={"ext": namespace}
        )
        extension.text = f"unknown-{label}"
    for label, value in (
        ("protected-field", entry.find("String[Key='Protected extra']/Value")),
        ("attachment", group.find("Entry/Binary/Value")),
    ):
        value.set(f"{{{namespace}}}label", f"unknown-{label}")
    etree.SubElement(meta, "MasterKeyChangeForceOnce").text = "True"
    save(db, output)


def generate_unknown_group_fixture(seed, output):
    db = PyKeePass(seed, password=MASTER)
    group = db.tree.xpath("//Group[Name='深い']")[0]
    extension = etree.SubElement(group, "{urn:commonsafe:synthetic-extension}Extension")
    extension.text = "unknown-group-child"
    save(db, output)


def generate(output):
    subprocess.run(
        ["cargo", "run", "--locked", "--example", "generate_corpus", "--", output],
        cwd=ROOT,
        check=True,
        timeout=180,
    )
    legacy = output / "3.1-aes-aes.kdbx"
    xc("db-create", "-q", "-p", "-t", "100", legacy, prompts=2)
    xc("add", "-q", "-u", "legacy-user", legacy, "Legacy synthetic")
    assert legacy.read_bytes()[8:12] == b"\x01\x00\x03\x00"

    seed = output / "4.1-aes-aes.kdbx"
    db = PyKeePass(seed, password=MASTER)
    # These entries use the XML structures common to 4.0 and 4.1. The library
    # writes a complete 4.0 container from the model and its version setting.
    db.kdbx.header.value.minor_version = 0
    del db.kdbx.header["data"]  # Rebuild the header from its fields.
    v40 = output / "4.0-aes-aes.kdbx"
    save(db, v40)
    assert PyKeePass(v40, password=MASTER).version == (4, 0)

    db = PyKeePass(seed, password=MASTER)
    etree.SubElement(
        db.tree.find("Meta"), "CommonsafeFixtureExtension"
    ).text = "unknown-meta"
    entry = db.tree.xpath("//Entry[String[Key='UserName']/Value=' first <user> ']")[0]
    etree.SubElement(entry, "CommonsafeFixtureExtension").text = "unknown-entry"
    save(db, output / "4.1-unknown-xml.kdbx")
    generate_namespaced_fixture(seed, output / "4.1-namespaced-xml.kdbx")
    generate_unknown_group_fixture(seed, output / "4.1-unknown-group-child.kdbx")

    db = PyKeePass(seed, password=MASTER)
    first = db.find_entries(username=" first <user> ", first=True)
    second = db.find_entries(uuid=UUID(int=12), first=True)
    assert first.uuid != second.uuid
    second.uuid = first.uuid
    save(db, output / "4.1-duplicate-uuid.kdbx")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="a new directory for synthetic fixtures"
    )
    generate(parser.parse_args().output.resolve())
