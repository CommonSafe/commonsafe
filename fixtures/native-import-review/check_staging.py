"""Independent readback of native review staging with fictional fixture data."""

import hashlib
import io
import sys
from importlib.metadata import version

from lxml import etree
from pykeepass import PyKeePass


def record():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    data = sys.stdin.buffer.read(size)
    assert len(data) == size
    return data


def field(entry, key):
    [value] = entry.xpath("String[Key=$key]/Value", key=key)
    return value.text or "", value.get("Protected") == "True"


def parts(entry):
    strings = entry.findall("String")
    keyed = {
        item.findtext("Key"): etree.tostring(item, method="c14n") for item in strings
    }
    assert len(strings) == len(keyed)
    return keyed, [
        etree.tostring(item, method="c14n") for item in entry if item.tag != "String"
    ]


assert version("pykeepass") == "4.1.1.post1"
before = record()
draft = record()
assert sys.stdin.buffer.read(1) == b""
assert draft.startswith(b"CSDRAFT1CSVLIB01")
candidate = draft[200:]
assert hashlib.sha256(candidate).digest() == draft[168:200]
password = "Fictional native import test master"
original = PyKeePass(io.BytesIO(before), password=password).tree
reopened = PyKeePass(io.BytesIO(candidate), password=password).tree
original_entries = original.xpath("Root/Group/Entry")
review_entries = reopened.xpath("Root/Group/Entry")
assert len(original_entries) == 2 and len(review_entries) == 4
for original_entry in original_entries:
    [retained] = [
        entry
        for entry in review_entries
        if entry.findtext("UUID") == original_entry.findtext("UUID")
    ]
    assert parts(original_entry) == parts(retained)
[chrome] = [
    entry for entry in review_entries if field(entry, "Title")[0] == "Fictional Café"
]
assert field(chrome, "UserName") == ("0007", False)
assert field(chrome, "Password") == (" =0007 ", True)
assert field(chrome, "Notes") == ('First, line\r\n第二行 "quoted"', True)
[android] = [
    entry for entry in review_entries if field(entry, "Title")[0] == "Fictional Android"
]
assert field(android, "Chrome Android app facet") == (
    "android://AbCdEf_12-34==@invalid.example.fixture/",
    True,
)
assert not android.xpath("String[Key='URL']")
print(
    "PASS PyKeePass independently verified native import draft and preserved originals"
)
