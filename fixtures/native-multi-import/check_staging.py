"""Independent encrypted readback of the three fictional drafts."""

import hashlib
import io
import sys
from importlib.metadata import version

from lxml import etree
from pykeepass import PyKeePass


def read():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    data = sys.stdin.buffer.read(size)
    assert len(data) == size
    return data


def field(entry, name):
    [value] = entry.xpath("String[Key=$name]/Value", name=name)
    return value.text or "", value.get("Protected") == "True"


assert version("pykeepass") == "4.1.1.post1"
for group, title, username, secret, notes, code in [
    ("Chosen mail", "Fictional Mail", "0001", "000009", "line one\nline two", "0007"),
    (
        "Chosen school",
        "Fictional School",
        "student",
        " =literal-fixture",
        "café",
        "0008",
    ),
    (
        "Chosen devices",
        "Fictional Router",
        "tester",
        "fictional-router",
        "equipment",
        "0009",
    ),
]:
    original, draft = read(), read()
    assert draft.startswith(b"CSDRAFT1CSVLIB01")
    assert hashlib.sha256(original).digest() == draft[120:152]
    assert hashlib.sha256(draft[200:]).digest() == draft[168:200]
    key = "Fictional multi-route import fixture"
    old = PyKeePass(io.BytesIO(original), password=key)
    new = PyKeePass(io.BytesIO(draft[200:]), password=key)
    assert len(old.entries) == 1 and len(new.entries) == 2
    [old_entry] = old.tree.xpath("Root/Group/Entry")
    [retained] = new.tree.xpath("Root/Group/Entry")

    def clean(element):
        return etree.tostring(element, method="c14n")

    assert clean(old_entry) == clean(retained)
    [entry] = new.tree.xpath("Root/Group/Group[Name=$name]/Entry", name=group)
    assert field(entry, "Title") == (title, False)
    assert field(entry, "UserName") == (username, False)
    assert field(entry, "Password") == (secret, True)
    assert field(entry, "Notes") == (notes, True)
    assert field(entry, "Recovery Code") == (code, True)
assert not sys.stdin.buffer.read(1)
print("PASS PyKeePass verified all three routed drafts and their original identities")
