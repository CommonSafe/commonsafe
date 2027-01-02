"""Characterize PyKeePass's XML tree writer on fixed synthetic controls only."""

from io import BytesIO
from pathlib import Path

from generate import MASTER
from lxml import etree
from pykeepass import PyKeePass


def password_value(db):
    values = db.tree.xpath(
        "/KeePassFile/Root//Group/Entry[String[Key='UserName']/Value=' first <user> ']"
        "/String[Key='Password']/Value"
    )
    assert len(values) == 1
    return values[0]


def check_edit(path, version):
    db = PyKeePass(path, password=MASTER)
    assert db.version == version, path.name
    original_password = " original 🔑 "
    edited_password = " updated 🔑 "
    value = password_value(db)
    assert value.text == original_password, path.name
    before = etree.tostring(db.tree, method="c14n")
    attachments = db.binaries

    value.text = edited_password
    output = BytesIO()
    db.save(output)
    output.seek(0)

    reopened = PyKeePass(output, password=MASTER)
    assert reopened.version == version, path.name
    assert reopened.binaries == attachments, path.name
    edited = password_value(reopened)
    assert edited.text == edited_password, path.name
    # Compare everything except the requested value change.
    edited.text = original_password
    assert etree.tostring(reopened.tree, method="c14n") == before, path.name
    print(
        f"{path.name} retained its version, unedited canonical XML and attachment bytes"
    )


if __name__ == "__main__":
    directory = Path(__file__).resolve().parent
    for name, version in (
        ("4.1-namespaced-xml.kdbx", (4, 1)),
        ("4.1-unknown-group-child.kdbx", (4, 1)),
        ("4.0-aes-aes.kdbx", (4, 0)),
    ):
        check_edit(directory / name, version)
