"""Independently reopen only the encrypted fictional workbook candidates."""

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
    return io.BytesIO(data)


def field(entry, name):
    [result] = entry.xpath("String[Key=$name]/Value", name=name)
    return result.text or "", result.get("Protected") == "True"


assert version("pykeepass") == "4.1.1.post1"
password = "Fictional XLSX package fixture only"
original = PyKeePass(record(), password=password).tree
candidate = PyKeePass(record(), password=password).tree
assert not sys.stdin.buffer.read(1)
[old] = original.xpath("Root/Group/Entry")
[retained] = candidate.xpath("Root/Group/Entry")
assert etree.tostring(old, method="c14n") == etree.tostring(retained, method="c14n")
entries = {
    field(entry, "Title")[0]: entry
    for entry in candidate.xpath("Root/Group/Group/Entry")
}
if sys.argv[1] == "family":
    assert set(entries) == {"Fixture Mail", "Fixture Bank"}
    mail, bank = entries["Fixture Mail"], entries["Fixture Bank"]
    assert mail.getparent().findtext("Name") == "Mail"
    assert bank.getparent().findtext("Name") == "Finance"
    assert field(mail, "Password") == ('  fixture,"quoted"👩‍💻  ', True)
    assert field(mail, "Notes") == ('line one\nline two, "quoted"', True)
    assert field(mail, "Recovery Code") == ("000018", True)
    assert field(bank, "UserName") == ("000123", False)
    assert field(bank, "Password") == ("00043820", True)
    assert field(bank, "Recovery Code") == ("009900", True)
else:
    assert sys.argv[1] == "other" and set(entries) == {"Fixture Router"}
    router = entries["Fixture Router"]
    assert router.getparent().findtext("Name") == "Infrastructure"
    assert field(router, "Password") == ("=literal-password-000", True)
    assert field(router, "Recovery Code") == ("", True)
print(
    "PASS PyKeePass verified reviewed workbook text, protection, and original entry identity"
)
