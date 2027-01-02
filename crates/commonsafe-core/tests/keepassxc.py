"""Compare KeePassXC's independent interpretation of synthetic vaults and edits."""

import os
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from difflib import unified_diff
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CLI = os.environ.get("KEEPASSXC_CLI", "keepassxc-cli")


def xc(command, path, *args, password="commonsafe-test"):
    return subprocess.run(
        [CLI, command, "-q", path, *args],
        input=(password + "\n").encode(),
        stdout=subprocess.PIPE,
        check=True,
        timeout=15,
    ).stdout


def interop_snapshot(path):
    tree = ET.fromstring(xc("export", path))
    entry = tree.find("./Root/Group/Group[Name='Synthetic']/Group[Name='Nested']/Entry")
    assert entry is not None
    assert entry.findtext("String[Key='Title']/Value") == "Interop"
    protected = entry.find("String[Key='Protected custom']/Value")
    assert (
        protected.text == "synthetic-custom"
        and protected.get("ProtectInMemory") == "True"
    )
    assert (
        entry.findtext("History/Entry/String[Key='Password']/Value")
        == "synthetic-history"
    )
    assert (
        tree.findtext("./Meta/CustomData/Item[Key='org.example.unknown']/Value")
        == "opaque synthetic metadata"
    )
    attachment = xc(
        "attachment-export", path, "Synthetic/Nested/Interop", "sample.txt", "--stdout"
    )
    assert attachment == b"Synthetic attachment"
    password = entry.find("String[Key='Password']/Value")
    assert password.get("ProtectInMemory") == "True"
    original = password.text
    password.text = "normalized"
    return original, normalized_xml(tree)


def normalized_xml(tree):
    # KeePassXC fills these absent fixture fields with its current import time.
    # The Rust equality test separately compares the stored optional timestamps.
    for tag in (
        "DatabaseNameChanged",
        "DatabaseDescriptionChanged",
        "DefaultUserNameChanged",
        "MasterKeyChanged",
        "RecycleBinChanged",
        "EntryTemplatesGroupChanged",
        "SettingsChanged",
    ):
        tree.find("./Meta/" + tag).text = "import time"
    custom = tree.find("./Meta/CustomData")
    if custom is not None:
        generated = custom.find("Item[Key='_LAST_MODIFIED']")
        if generated is not None:
            custom.remove(generated)
    ET.indent(tree)
    return ET.tostring(tree)


def check_equal(original, edited):
    if original != edited:
        raise AssertionError(
            "\n".join(
                unified_diff(
                    original.decode().splitlines(), edited.decode().splitlines()
                )
            )
        )


def run_roundtrip(output, *args):
    subprocess.run(
        ["cargo", "run", "--locked", "--bin", "roundtrip", "--", output, *args],
        cwd=ROOT,
        check=True,
        timeout=180,
    )


def compare_duplicates(original, edited):
    original_tree = ET.fromstring(xc("export", original))
    edited_tree = ET.fromstring(xc("export", edited))
    group = "./Root/Group/Group[Name='Duplicates']"
    original_group = original_tree.find(group)
    edited_group = edited_tree.find(group)
    assert original_group is not None and edited_group is not None
    assert (
        len(original_group.findall("Entry")) == len(edited_group.findall("Entry")) == 2
    )
    assert all(
        entry.findtext("String[Key='Title']/Value") == "Shared login"
        for entry in original_group.findall("Entry")
    )
    first = original_group.find("Entry")  # The CLI selects the first UUID.
    assert first.findtext("String[Key='UserName']/Value") == "first-user"
    uuid = first.findtext("UUID")
    assert uuid
    target = edited_group.find(f"Entry[UUID='{uuid}']")
    assert target is not None
    for field, expected in (
        ("Title", "Café & <login>"),
        ("UserName", "édité & <user>"),
        ("URL", "https://edited.example/?a=1&b=2"),
    ):
        value = target.find(f"String[Key='{field}']/Value")
        assert value is not None and value.text == expected
        value.text = first.findtext(f"String[Key='{field}']/Value")
    check_equal(normalized_xml(original_tree), normalized_xml(edited_tree))


CORPUS = ROOT / "fixtures/compatibility-v1"
CORPUS_MASTER = "commonsafe-corpus"
CORPUS_TARGET = "AAAAAAAAAAAAAAAAAAAACw=="
CORPUS_GROUP = (
    "./Root/Group[Name='Compatibility']/Group[Name='Équipe']/Group[Name='深い']"
)


def corpus_export(path):
    return ET.fromstring(xc("export", path, password=CORPUS_MASTER))


def corpus_snapshot(path, expected_password, attachment_path):
    tree = corpus_export(path)
    group = tree.find(CORPUS_GROUP)
    assert group is not None, path
    duplicate_titles = group.findall("Entry/String[Key='Title']/Value")
    assert [node.text for node in duplicate_titles].count("Café & 雪") == 2, path

    target = group.find(f"Entry[UUID='{CORPUS_TARGET}']")
    assert target is not None, path
    password = target.find("String[Key='Password']/Value")
    assert password.text == expected_password, path
    assert password.get("ProtectInMemory") == "True", path
    protected = target.find("String[Key='Protected extra']/Value")
    assert (
        protected.text == " private 東京 🔒 "
        and protected.get("ProtectInMemory") == "True"
    ), path
    assert (
        target.findtext("History/Entry/String[Key='Password']/Value") == "historical 🔑"
    ), path
    metadata = "./Meta/CustomData/Item[Key='org.example.fixture']/Value"
    assert tree.findtext(metadata) == "opaque metadata & 雪", path

    other = group.find("Entry[UUID='AAAAAAAAAAAAAAAAAAAADA==']")
    assert other is not None, path
    assert other.findtext("String[Key='UserName']/Value") == "", path
    assert other.findtext("String[Key='URL']/Value") == "", path
    assert other.findtext("String[Key='Password']/Value") == "界" * 2048, path
    empty = group.find("Entry[UUID='AAAAAAAAAAAAAAAAAAAADQ==']")
    assert empty.findtext("String[Key='Password']/Value") == "", path

    xc(
        "attachment-export",
        path,
        "Équipe/深い/Binary sample",
        "sample.bin",
        attachment_path,
        password=CORPUS_MASTER,
    )
    try:
        assert attachment_path.read_bytes() == bytes([0, 255, 10, 128, 0, 65, 13]), path
    finally:
        attachment_path.unlink()

    password.text = "normalized"
    return normalized_xml(tree)


def compare_corpus(directory):
    outputs = directory / "corpus"
    outputs.mkdir()
    subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "--lib",
            "corpus::one_edit_preserves_the_modeled_kdbx41_matrix",
            "--",
            "--exact",
        ],
        cwd=ROOT,
        check=True,
        timeout=180,
        env={**os.environ, "COMMONSAFE_CORPUS_OUTPUT": str(outputs)},
    )

    attachment = directory / "attachment.bin"
    for cipher, kdf in product(
        ("aes", "chacha20", "twofish"), ("aes", "argon2d", "argon2id")
    ):
        name = f"4.1-{cipher}-{kdf}.kdbx"
        original = corpus_snapshot(CORPUS / name, " original 🔑 ", attachment)
        edited = corpus_snapshot(outputs / name, " updated 🔑 ", attachment)
        check_equal(original, edited)

    legacy = corpus_export(CORPUS / "3.1-aes-aes.kdbx")
    assert legacy.findtext(".//Entry/String[Key='Title']/Value") == "Legacy synthetic"
    original = corpus_snapshot(CORPUS / "4.1-aes-aes.kdbx", " original 🔑 ", attachment)
    for name in (
        "4.0-aes-aes",
        "4.1-unknown-xml",
        "4.1-namespaced-xml",
        "4.1-unknown-group-child",
    ):
        # KeePassXC's export is a projection of its model. The Rust tests inspect
        # the original embedded XML to establish what the projection leaves out.
        control = corpus_snapshot(CORPUS / f"{name}.kdbx", " original 🔑 ", attachment)
        check_equal(original, control)
    print(
        "KeePassXC verified all nine KDBX 4.1 edits and independently opened the 3.1 and 4.0 controls."
    )
    print(
        "KeePassXC preserved the visible controls in its export while omitting the XML extensions."
    )


with tempfile.TemporaryDirectory() as directory:
    output = Path(directory) / "edited.kdbx"
    run_roundtrip(output)
    before, original = interop_snapshot(ROOT / "fixtures/interop.kdbx")
    after, edited = interop_snapshot(output)
    assert (before, after) == ("synthetic-before", "synthetic-after")
    check_equal(original, edited)
    print(
        "KeePassXC verified the password edit, protected fields, history, attachment and remaining exported XML."
    )

    output = Path(directory) / "edited-duplicates.kdbx"
    run_roundtrip(output, "duplicates")
    compare_duplicates(ROOT / "fixtures/duplicates.kdbx", output)
    print(
        "KeePassXC verified title, username and URL edits on one UUID and preserved the other duplicate."
    )

    compare_corpus(Path(directory))
