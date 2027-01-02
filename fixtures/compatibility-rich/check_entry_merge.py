"""Read back an isolated fictional entry merge; stdout contains status only."""

import sys
from importlib.metadata import version
from io import BytesIO

from pykeepass import PyKeePass
from pykeepass.exceptions import CredentialsError

PASSWORD = "Synthetic merge foundation test only"


def read_frame(stream):
    size = stream.read(4)
    assert len(size) == 4
    count = int.from_bytes(size, "little")
    assert 0 < count <= 1024 * 1024
    data = stream.read(count)
    assert len(data) == count
    return data


def fields(entry):
    return {
        node.findtext("Key"): (
            node.findtext("Value"),
            node.find("Value").get("Protected"),
        )
        for node in entry.findall("String")
    }


def binaries(vault, entry):
    pool = vault.payload.inner_header.binary
    return {
        node.findtext("Key"): bytes(pool[int(node.find("Value").get("Ref"))].data)
        for node in entry.findall("Binary")
    }


def main():
    assert version("pykeepass") == "4.1.1.post1"
    original = read_frame(sys.stdin.buffer)
    candidate = read_frame(sys.stdin.buffer)
    assert not sys.stdin.buffer.read(1)
    before = PyKeePass(BytesIO(original), password=PASSWORD)
    after = PyKeePass(BytesIO(candidate), password=PASSWORD)
    try:
        PyKeePass(BytesIO(candidate), password="Fictional wrong merge password")
    except CredentialsError:
        pass
    else:
        raise AssertionError("The wrong fixture password was accepted")

    first, second, third = before.tree.xpath("Root/Group/Entry")
    [merged] = after.tree.xpath("Root/Group/Entry")
    assert merged.findtext("UUID") == first.findtext("UUID")
    result = fields(merged)
    for key in ("UserName", "Password", "otp"):
        assert result[key] == fields(second)[key]
    assert result["Notes"] == (
        "User-reviewed combined notes\nwith exact whitespace ",
        "True",
    )
    assert result["Reference"] == fields(first)["Reference"]
    assert result["Other field"] == fields(third)["Other field"]
    assert "Favorite" in merged.findtext("Tags").split(";")
    assert binaries(after, merged) == {
        "receipt.txt": b"\x01\x05\x00\x01",
        "receipt.txt (2)": b"\x00\x04\x04",
        "receipt.txt (3)": b"\x00\x05\x00\x02",
    }
    [history] = merged.findall("History/Entry")
    assert fields(history) == fields(first)
    assert binaries(after, history) == binaries(before, first)
    donors = {
        entry.findtext("UUID"): entry
        for entry in after.tree.xpath("Root/Group/Group/Entry")
    }
    assert donors.keys() == {second.findtext("UUID"), third.findtext("UUID")}
    for source in (second, third):
        donor = donors[source.findtext("UUID")]
        assert fields(donor) == fields(source)
        assert binaries(after, donor) == binaries(before, source)
        assert donor.getparent().findtext("UUID") == after.tree.findtext(
            "Meta/RecycleBinUUID"
        )
    print(
        "PASS independent PyKeePass reopened the merged survivor, history, and recycled donor bytes"
    )


if __name__ == "__main__":
    main()
