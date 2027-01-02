"""Independently reopen two synthetic credential staging frames from stdin."""

import sys
from hashlib import sha256
from importlib.metadata import version
from io import BytesIO

from check import projection
from pykeepass import PyKeePass
from pykeepass.exceptions import CredentialsError

ORIGINAL = "CommonSafe rotation fixture old only"
REPLACEMENT = "CommonSafe rotation fixture new only"
WRONG = "CommonSafe rotation fixture unrecognized only"


def frame(stream):
    size = stream.read(4)
    assert len(size) == 4
    count = int.from_bytes(size, "little")
    assert 0 < count <= 1024 * 1024
    value = stream.read(count)
    assert len(value) == count
    return value


def refuses(data, password):
    try:
        PyKeePass(BytesIO(data), password=password)
    except CredentialsError:
        return True
    return False


def main():
    assert version("pykeepass") == "4.1.1.post1"
    source = frame(sys.stdin.buffer)
    candidate = frame(sys.stdin.buffer)
    assert sys.stdin.buffer.read(1) == b""
    assert sha256(source).digest() != sha256(candidate).digest()
    first = PyKeePass(BytesIO(source), password=ORIGINAL)
    second = PyKeePass(BytesIO(candidate), password=REPLACEMENT)
    assert first.version == second.version == (4, 1)
    assert projection(first) == projection(second)
    assert refuses(source, REPLACEMENT) and refuses(candidate, ORIGINAL)
    assert refuses(source, WRONG) and refuses(candidate, WRONG)
    assert first.encryption_algorithm == second.encryption_algorithm
    a = first.kdbx.header.value.dynamic_header
    b = second.kdbx.header.value.dynamic_header
    assert a.compression_flags.data == b.compression_flags.data
    ak = a.kdf_parameters.data.dict
    bk = b.kdf_parameters.data.dict
    assert ak.keys() == bk.keys()
    assert all(ak[key].value == bk[key].value for key in ak if key != "S")
    assert ak["S"].value != bk["S"].value
    assert (bk["M"].value, bk["I"].value, bk["P"].value) == (64 * 1024 * 1024, 3, 2)
    before = first.payload.inner_header
    after = second.payload.inner_header
    assert (
        before.protected_stream_id.data == after.protected_stream_id.data == "chacha20"
    )
    assert (
        len(before.protected_stream_key.data)
        == len(after.protected_stream_key.data)
        == 64
    )
    assert before.protected_stream_key.data != after.protected_stream_key.data
    assert [bytes(item.data) for item in before.binary] == [
        bytes(item.data) for item in after.binary
    ]
    print("PASS independent dual-credential, exact XML, binary graph, and KDF readback")


if __name__ == "__main__":
    main()
