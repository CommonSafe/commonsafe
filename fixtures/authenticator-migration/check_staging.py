"""Independent readback and fixed-time code check, for fictional fixtures only."""

import base64
import hmac
import io
import struct
import sys
from importlib.metadata import version
from urllib.parse import parse_qs, unquote, urlsplit

from lxml import etree
from pykeepass import PyKeePass


def read_candidate():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    body = sys.stdin.buffer.read(size)
    assert len(body) == size
    return io.BytesIO(body)


def parts(entry):
    fields = entry.findall("String")
    keyed = {
        field.findtext("Key"): etree.tostring(field, method="c14n") for field in fields
    }
    assert len(fields) == len(keyed)
    return keyed, [
        etree.tostring(child, method="c14n") for child in entry if child.tag != "String"
    ]


def code(parameters):
    secret = parameters["secret"][0]
    seed = base64.b32decode(secret + "=" * (-len(secret) % 8))
    digest = hmac.digest(
        seed, struct.pack(">Q", 59 // 30), parameters["algorithm"][0].lower()
    )
    offset = digest[-1] & 15
    value = struct.unpack_from(">I", digest, offset)[0] & 0x7FFFFFFF
    digits = int(parameters["digits"][0])
    return str(value % (10**digits)).zfill(digits)


assert version("pykeepass") == "4.1.1.post1"
password = "Fictional Authenticator fixture password only"
original = PyKeePass(read_candidate(), password=password).tree
candidate = PyKeePass(read_candidate(), password=password).tree
assert sys.stdin.buffer.read(1) == b""
if sys.argv[1:] == ["native"]:
    [old] = original.xpath("Root/Group/Entry")
    [retained] = candidate.xpath("Root/Group/Entry")
    [group] = candidate.xpath("Root/Group/Group[Name='Fictional imported codes']")
    new = group.findall("Entry")
else:
    assert sys.argv[1:] == []
    [old] = original.xpath("Root/Group/Group/Entry")
    [retained, *new] = candidate.xpath("Root/Group/Group/Entry")
assert parts(old) == parts(retained)
assert len(new) == 4
assert len({entry.findtext("UUID") for entry in (retained, *new)}) == 5
for entry, (name, issuer, algorithm, expected) in zip(
    new,
    [
        ("Fictional Café: 0008/a?b", "Fictional Café", "SHA1", "94287082"),
        ("Fictional 2", "Co & Co", "SHA256", "46119246"),
        ("Fictional Café: 0008/a?b", "Fictional Café", "SHA512", "90693936"),
        ("Fictional alternate name", "", "SHA1", "287082"),
    ],
    strict=True,
):
    [field] = entry.xpath("String[Key='otp']/Value")
    assert field.get("Protected") == "True"
    assert not entry.xpath("String[Key='Password']")
    uri = urlsplit(field.text)
    assert (uri.scheme, uri.netloc, unquote(uri.path[1:])) == ("otpauth", "totp", name)
    parameters = parse_qs(uri.query, keep_blank_values=True, strict_parsing=True)
    assert parameters["issuer"] == [issuer] and parameters["algorithm"] == [algorithm]
    assert parameters["period"] == ["30"] and code(parameters) == expected
print(
    "PASS independent PyKeePass reopened four protected synthetic TOTP fields and verified fixed-time codes"
)
