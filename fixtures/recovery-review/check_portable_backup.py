"""Independent reader for fictional portable backup acceptance."""

import hashlib
import io
import sys
from importlib.metadata import version

from pykeepass import PyKeePass


def record():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    payload = sys.stdin.buffer.read(size)
    assert len(payload) == size
    return payload


def inventory(data, password):
    database = PyKeePass(io.BytesIO(data), password=password)
    return [(entry.uuid, entry.title) for entry in database.entries]


assert version("pykeepass") == "4.1.1.post1"
password = record().decode("utf-8")
assert password
original, backup, draft = record(), record(), record()
restored = record() if sys.argv[1:] == ["restore"] else None
assert not sys.stdin.buffer.read(1)
assert backup == original
saved = inventory(original, password)
assert inventory(backup, password) == saved
assert [name for _, name in saved] == ["Fictional saved entry"]
assert draft.startswith(b"CSDRAFT1CSVLIB01")
assert hashlib.sha256(original).digest() == draft[120:152]
assert hashlib.sha256(draft[200:]).digest() == draft[168:200]
draft_entries = inventory(draft[200:], password)
assert set(saved).issubset(draft_entries)
assert sorted(name for _, name in draft_entries) == [
    "Fictional saved entry",
    "Fictional unsaved entry",
]
if restored is not None:
    assert restored == backup
    assert inventory(restored, password) == saved
    print("PASS independent PyKeePass reopened the exact restored backup")
print("PASS PyKeePass reopened the exact backup and separate recovery draft")
