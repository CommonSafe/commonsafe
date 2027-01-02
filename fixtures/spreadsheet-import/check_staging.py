"""Independent readback of CommonSafe's disposable spreadsheet staging fixture."""

import hashlib
import json
import sys
from importlib.metadata import version
from pathlib import Path

from lxml import etree
from pykeepass import PyKeePass

PASSWORD = "CommonSafe fictional staging test only"
FIELDS = (
    ("Title", 0, False),
    ("URL", 1, False),
    ("UserName", 2, False),
    ("Password", 3, True),
    ("Notes", 4, True),
    ("Recovery Code", 7, True),
    ("Other Info", 8, False),
)


def value(entry, key):
    [field] = entry.xpath("String[Key=$key]/Value", key=key)
    return field.text or "", field.get("Protected") == "True"


def main():
    assert version("pykeepass") == "4.1.1.post1"
    original, staged = map(Path, sys.argv[1:3])
    indexes = [int(index) for index in sys.argv[3:]]
    expected = json.loads(Path(__file__).with_name("expected.json").read_bytes())
    rows = [expected["records_exact"][index] for index in indexes]
    original_digest = hashlib.sha256(original.read_bytes()).digest()
    before = PyKeePass(original, password=PASSWORD).tree
    after = PyKeePass(staged, password=PASSWORD).tree
    root_entries = "Root/Group/Entry"
    [old] = before.xpath(root_entries)
    [retained] = after.xpath(root_entries)
    assert etree.tostring(old, method="c14n") == etree.tostring(retained, method="c14n")

    def group_ids(tree):
        return {
            group.findtext("Name"): group.findtext("UUID")
            for group in tree.xpath("Root/Group/Group")
        }

    assert group_ids(before) == group_ids(after)
    new_entries = after.xpath("Root/Group/Group/Entry")
    assert len(new_entries) == len(rows)
    assert (
        len({entry.findtext("UUID") for entry in [retained, *new_entries]})
        == len(rows) + 1
    )
    for row in rows:
        [entry] = [
            entry
            for entry in new_entries
            if value(entry, "UserName")[0] == row[2]
            and value(entry, "Password")[0] == row[3]
        ]
        assert entry.getparent().findtext("Name") == row[5]
        for key, column, protected in FIELDS:
            assert value(entry, key) == (row[column], protected)
    assert hashlib.sha256(original.read_bytes()).digest() == original_digest
    print(f"PASS independent PyKeePass readback of {len(rows)} staged fixture rows")


if __name__ == "__main__":
    main()
