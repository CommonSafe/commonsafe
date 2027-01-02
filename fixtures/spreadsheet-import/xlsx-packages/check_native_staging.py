"""Independent reader for the native fictional workbook fixture only."""

import hashlib
import io
import sys
from importlib.metadata import version

from pykeepass import PyKeePass


def record():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    data = sys.stdin.buffer.read(size)
    assert len(data) == size
    return data


def field(entry, name):
    [value] = entry.xpath("String[Key=$name]/Value", name=name)
    return value.text or "", value.get("Protected") == "True"


def entries(data, password):
    return PyKeePass(io.BytesIO(data), password=password).tree.xpath("Root/Group/Entry")


assert version("pykeepass") == "4.1.1.post1"
original, draft = record(), record()
assert not sys.stdin.buffer.read(1)
assert draft.startswith(b"CSDRAFT1CSVLIB01")
assert hashlib.sha256(original).digest() == draft[120:152]
assert hashlib.sha256(draft[200:]).digest() == draft[168:200]
password = "Fictional XLSX native fixture only"
known = {
    field(entry, "Title")[0]: entry.findtext("UUID")
    for entry in entries(original, password)
}
candidate = {
    field(entry, "Title")[0]: entry for entry in entries(draft[200:], password)
}
assert len(known) == 2
assert {title: candidate[title].findtext("UUID") for title in known} == known
if sys.argv[1] == "family":
    assert len(candidate) == 4
    mail, bank = candidate["Fixture Mail"], candidate["Fixture Bank"]
    assert field(mail, "Notes") == ('line one\nline two, "quoted"', True)
    assert field(mail, "Recovery Code") == ("000018", True)
    assert field(bank, "UserName") == ("000123", False)
    assert field(bank, "Password") == ("00043820", True)
    assert field(bank, "Recovery Code") == ("009900", True)
else:
    assert sys.argv[1] == "other" and len(candidate) == 3
    router = candidate["Fixture Router"]
    assert field(router, "Password") == ("=literal-password-000", True)
    assert field(router, "Recovery Code") == ("", True)
print(
    "PASS PyKeePass independently verified native workbook draft text, protection and original identities"
)
