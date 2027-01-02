"""Independent readback of the fictional native comparison candidate."""

import hashlib
import io
import sys
from importlib.metadata import version

from pykeepass import PyKeePass


def record():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    value = sys.stdin.buffer.read(size)
    assert len(value) == size
    return value


def field(entry, key):
    [value] = entry._element.xpath("String[Key=$key]/Value", key=key)
    return value.text or "", value.get("Protected") == "True"


def checked_entries(database):
    return {entry.title: entry for entry in database.entries}


assert version("pykeepass") == "4.1.1.post1"
original, recovery = record(), record()
assert not sys.stdin.buffer.read(1)
assert recovery.startswith(b"CSDRAFT1CSVLIB01")
assert recovery[120:152] == hashlib.sha256(original).digest()
candidate = recovery[200:]
assert recovery[168:200] == hashlib.sha256(candidate).digest()
password = "Fictional native merge test master"
before = checked_entries(PyKeePass(io.BytesIO(original), password=password))
after = checked_entries(PyKeePass(io.BytesIO(candidate), password=password))
survivor = after["Fictional entry 0"]
assert survivor.uuid == before["Fictional entry 0"].uuid
assert after["Committed concurrently"].uuid == before["Committed concurrently"].uuid
for name in ("UserName", "Password", "URL", "otp"):
    assert field(survivor, name) == field(before["Fictional entry 1"], name)
assert field(survivor, "Fixture reference") == ("Fictional protected reference", True)
assert field(survivor, "Notes")[0] == "Fictional reviewed notes\nSecond line"
files = {attachment.filename: attachment.data for attachment in survivor.attachments}
assert files["evidence.txt"] == b"Fictional comparison attachment <literal>.\n"
assert files["evidence.txt (2)"] == b"Different fictional comparison attachment.\n"
assert files["inactive.html"] == b"<p>Fictional inactive attachment.</p>\n"
assert len(files) == 3
print(
    "PASS PyKeePass confirmed the kept identity, intact credential bundle, multiline notes and distinct attachments"
)
