"""Independent encrypted readback for the private recovery eligibility test."""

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


assert version("pykeepass") == "4.1.1.post1"
saved, draft = record(), record()
committed = record() if sys.argv[1:] == ["adopted"] else None
assert not sys.stdin.buffer.read(1)
assert draft.startswith(b"CSDRAFT1CSVLIB01")
candidate = draft[200:]
assert hashlib.sha256(saved).digest() == draft[120:152]
assert hashlib.sha256(candidate).digest() == draft[168:200]
password = "Fictional recovery eligibility passphrase"
original = PyKeePass(io.BytesIO(saved), password=password)
recovery = PyKeePass(io.BytesIO(candidate), password=password)
assert [entry.title for entry in original.entries] == ["Fictional saved entry"]
assert sorted(entry.title for entry in recovery.entries) == [
    "Fictional draft entry",
    "Fictional saved entry",
]
assert original.entries[0].uuid in {entry.uuid for entry in recovery.entries}
print("PASS PyKeePass independently reopened the exact original and recovery candidate")

if committed is not None:
    assert committed == candidate
    adopted = PyKeePass(io.BytesIO(committed), password=password)
    assert sorted(entry.title for entry in adopted.entries) == [
        "Fictional draft entry",
        "Fictional saved entry",
    ]
    assert {entry.uuid for entry in adopted.entries} == {
        entry.uuid for entry in recovery.entries
    }
    print(
        "PASS PyKeePass independently reopened old and new committed ciphertext and the retained draft"
    )
