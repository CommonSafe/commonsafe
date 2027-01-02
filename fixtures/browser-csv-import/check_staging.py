"""Independent PyKeePass reader for disposable CommonSafe browser test candidates."""

import io
import sys
from importlib.metadata import version

from lxml import etree
from pykeepass import PyKeePass


def receive():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    assert 0 < size <= 1024 * 1024
    data = sys.stdin.buffer.read(size)
    assert len(data) == size
    return io.BytesIO(data)


def value(entry, key):
    [field] = entry.xpath("String[Key=$key]/Value", key=key)
    return field.text or "", field.get("Protected") == "True"


def assert_absent(entry, key):
    assert not entry.xpath("String[Key=$key]", key=key)


assert version("pykeepass") == "4.1.1.post1"
password = "Private fictional browser staging fixture"
before = PyKeePass(receive(), password=password).tree
after = PyKeePass(receive(), password=password).tree
assert sys.stdin.buffer.read(1) == b""
[old] = before.xpath("Root/Group/Group/Entry")
[retained, first, second] = after.xpath("Root/Group/Group/Entry")


# KDBX entry string ordering is not semantic. Require the exact keyed fields
# and canonical XML for all other children, including Times and UUID.
def entry_parts(entry):
    strings = entry.findall("String")
    keyed = {
        field.findtext("Key"): etree.tostring(field, method="c14n") for field in strings
    }
    assert len(keyed) == len(strings)
    other = [
        etree.tostring(child, method="c14n") for child in entry if child.tag != "String"
    ]
    return keyed, other


assert entry_parts(old) == entry_parts(retained)
assert before.findtext("Root/Group/Group/UUID") == after.findtext(
    "Root/Group/Group/UUID"
)
assert len({entry.findtext("UUID") for entry in (retained, first, second)}) == 3

kind = sys.argv[1]
if kind == "chrome":
    assert value(first, "Title") == ("Fictional Café", False)
    assert value(first, "UserName") == ("0007", False)
    assert value(first, "Password") == (" =0007 ", True)
    assert value(first, "Notes") == ('First, line\r\n第二行 "quoted"', True)
    assert value(second, "Chrome Android app facet") == (
        "android://AbCdEf_12-34==@invalid.example.fixture/",
        True,
    )
    assert_absent(second, "URL")
elif kind == "firefox":
    assert value(first, "Firefox source GUID") == (
        "{0f1f1234-0000-4000-8000-000000000001}",
        True,
    )
    assert value(first, "Firefox HTTP realm") == ("Fictional private realm", True)
    assert value(first, "Firefox last used (Unix ms)") == ("0", True)
    assert value(first, "Firefox password changed (Unix ms)") == ("", True)
    assert value(second, "Firefox form action") == (
        "https://submit.example.invalid",
        True,
    )
    assert value(second, "Firefox created (Unix ms)") == ("0000", True)
    for entry in (first, second):
        assert_absent(entry, "URL")
elif kind == "apple":
    assert value(first, "UserName") == ("0003", False)
    assert value(first, "Password") == ("  leading  ", True)
    assert value(first, "Notes") == ("Ligne 1\r\n行 2", True)
    assert value(first, "otp") == (
        "otpauth://totp/Fictional?secret=JBSWY3DPEHPK3PXP",
        True,
    )
    assert_absent(second, "otp")
else:
    raise AssertionError("Unknown fictional source")
print(f"PASS independent PyKeePass verified the staged {kind} candidate")
