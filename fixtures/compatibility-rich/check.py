"""Generate and independently inspect fixed, synthetic KDBX 4.1 specimens."""

import argparse
from base64 import b64encode
from copy import deepcopy
from importlib.metadata import version as package_version
from io import BytesIO
from pathlib import Path
from secrets import token_bytes
from xml.etree import ElementTree

from lxml import etree
from pykeepass import PyKeePass, create_database

MASTER = "commonsafe-corpus"
SOURCE = "pykeepass-rich.kdbx"
STANDARD_KEY = "pykeepass-rich-standard-key.kdbx"
CANDIDATE = "commonsafe-edited-pykeepass.kdbx"
STANDARD_CANDIDATE = "commonsafe-edited-pykeepass-standard-key.kdbx"
REVERSE = "commonsafe-created-rich.kdbx"
ORIGINAL_TITLE = "Independent synthetic login"
EDITED_TITLE = "CommonSafe edited synthetic login"
ICON = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aJxsAAAAASUVORK5CYII="
PROTECTED = bytes([0, 255, 17, 0])
PLAIN = bytes([9, 0, 13])
NATIVE_BINARY = bytes([0, 255, 10, 128, 0, 65, 13])
DATE = "AEPT1w4AAAA="


def node(parent, name, value=None, **attributes):
    child = etree.SubElement(parent, name, **attributes)
    child.text = value
    return child


def identifier(number):
    return b64encode(number.to_bytes(16, "big")).decode("ascii")


def times(parent):
    stamps = node(parent, "Times")
    node(stamps, "CreationTime", DATE)
    node(stamps, "ExpiryTime", DATE)
    node(stamps, "Expires", "True")


def group(parent, number, name, tags=None):
    element = node(parent, "Group")
    node(element, "UUID", identifier(number))
    node(element, "Name", name)
    if tags:
        node(element, "Tags", tags)
    times(element)
    node(element, "IsExpanded", "True")
    node(element, "EnableAutoType", "null")
    node(element, "EnableSearching", "null")
    return element


def attachment(entry, name, index):
    field = node(entry, "Binary")
    node(field, "Key", name)
    node(field, "Value", Ref=str(index))


def add_entry(parent):
    entry = node(parent, "Entry")
    node(entry, "UUID", identifier(25))
    node(entry, "CustomIconUUID", identifier(24))
    node(entry, "Tags", "family;sample")
    times(entry)
    for name, value, protected in (
        ("Title", ORIGINAL_TITLE, False),
        ("UserName", "synthetic-user", False),
        ("Password", "old synthetic password", True),
        ("Email", "synthetic@example.invalid", False),
        ("Recovery reference", "private synthetic 東京", True),
    ):
        field = node(entry, "String")
        node(field, "Key", name)
        node(field, "Value", value, **({"Protected": "True"} if protected else {}))
    attachment(entry, "original.bin", 0)
    node(entry, "QualityCheck", "True")

    earlier = deepcopy(entry)
    entry.remove(entry.find("QualityCheck"))
    field_value(entry, "Password").text = "current synthetic password"
    entry.find("Binary/Key").text = "live.bin"
    attachment(entry, "alias.bin", 0)
    attachment(entry, "plain.bin", 1)
    node(entry, "History").append(earlier)
    node(entry, "QualityCheck", "True")


def generate(directory):
    # Author the source tree directly with lxml. PyKeePass writes the independent
    # 4.1 file, including its protected strings and flagged attachment pool.
    db = create_database(BytesIO(), password=MASTER)
    db.kdbx.header.value.minor_version = 1
    kdf = db.kdbx.header.value.dynamic_header.kdf_parameters.data.dict
    kdf["M"].value = 1024 * 1024
    kdf["I"].value = 2
    kdf["P"].value = 1
    del db.kdbx.header[
        "data"
    ]  # Serialize the configured fields, not the blank header cache.
    root = db.tree.getroot()
    for child in list(root):
        root.remove(child)
    meta = node(root, "Meta")
    node(meta, "Generator", "PyKeePass synthetic interoperability")
    node(meta, "DatabaseName", "Independent synthetic specimen")
    icon = node(node(meta, "CustomIcons"), "Icon")
    node(icon, "UUID", identifier(24))
    node(icon, "Name", "Independent synthetic icon")
    node(icon, "LastModificationTime", DATE)
    node(icon, "Data", ICON)
    item = node(node(meta, "CustomData"), "Item")
    node(item, "Key", "org.example.independent")
    node(item, "Value", "exact synthetic metadata")
    node(item, "LastModificationTime", DATE)
    contents = node(root, "Root")
    top = group(contents, 21, "Independent synthetic root")
    parent = group(top, 22, "Household", "household")
    add_entry(group(parent, 23, "Services"))
    deleted = node(node(contents, "DeletedObjects"), "DeletedObject")
    node(deleted, "UUID", identifier(26))
    node(deleted, "DeletionTime", DATE)
    assert db.add_binary(PROTECTED, protected=True) == 0
    assert db.add_binary(PLAIN, protected=False) == 1
    save_specimen(db, directory / STANDARD_KEY)
    # Author a separate synthetic fixture matching the existing writer's
    # former 32-byte ChaCha20 inner seed profile. Keep the standard specimen.
    db.payload.inner_header.protected_stream_key.data = token_bytes(32)
    save_specimen(db, directory / SOURCE)


def save_specimen(db, path):
    output = BytesIO()
    db.save(output)
    output.seek(0)
    independent_read(PyKeePass(output, password=MASTER), ORIGINAL_TITLE)
    with path.open("xb") as target:
        target.write(output.getvalue())


def field_value(entry, key):
    values = entry.xpath("String[Key=$key]/Value", key=key)
    assert len(values) == 1
    return values[0]


def assert_field(entry, key, value, protected=False):
    field = field_value(entry, key)
    assert (field.text, field.get("Protected")) == (
        value,
        "True" if protected else None,
    ), key


def assert_binaries(db, expected):
    actual = [bytes(binary.data) for binary in db.payload.inner_header.binary]
    assert actual == expected, "inner binary bytes, order or protection flag"


def assert_icon(db, entry, name):
    icons = db.tree.xpath("Meta/CustomIcons/Icon")
    assert len(icons) == 1
    assert icons[0].findtext("UUID") == entry.findtext("CustomIconUUID")
    assert icons[0].findtext("Name") == name
    assert icons[0].findtext("Data") == ICON


def attachment_map(entry):
    return {
        binary.findtext("Key"): binary.find("Value").get("Ref")
        for binary in entry.findall("Binary")
    }


def independent_read(db, title):
    assert db.version == (4, 1)
    parents = db.tree.xpath("Root/Group/Group/Group")
    assert len(parents) == 1
    parent = parents[0]
    assert parent.findtext("Name") == "Services"
    assert parent.getparent().findtext("Name") == "Household"
    assert parent.getparent().findtext("Tags") == "household"
    entry = parent.find("Entry")
    assert_field(entry, "Title", title)
    assert_field(entry, "Email", "synthetic@example.invalid")
    assert_field(entry, "Recovery reference", "private synthetic 東京", True)
    assert_field(entry, "Password", "current synthetic password", True)
    assert entry.findtext("UUID") == identifier(25)
    assert entry.findtext("Tags") == "family;sample"
    assert entry.findtext("Times/Expires") == "True"
    assert entry.findtext("Times/ExpiryTime") == DATE
    versions = entry.findall("History/Entry")
    assert len(versions) == 1
    assert_field(versions[0], "Title", ORIGINAL_TITLE)
    assert_field(versions[0], "Password", "old synthetic password", True)
    assert attachment_map(versions[0]) == {"original.bin": "0"}
    assert attachment_map(entry) == {
        "live.bin": "0",
        "alias.bin": "0",
        "plain.bin": "1",
    }
    assert_binaries(db, [b"\x01" + PROTECTED, b"\x00" + PLAIN])
    assert_icon(db, entry, "Independent synthetic icon")
    assert db.tree.findtext("Root/DeletedObjects/DeletedObject/UUID") == identifier(26)
    return entry


def projection(db):
    return project_tree(deepcopy(db.tree))


def project_tree(tree):
    # The KDBX writer may reorder only these map fields. All other
    # children, values and attributes remain subject to exact comparison.
    for entry in tree.xpath("//Entry"):
        for label in ("String", "Binary"):
            matches = entry.findall(label)
            if matches:
                index = entry.index(matches[0])
                assert list(entry)[index : index + len(matches)] == matches
                for item in matches:
                    entry.remove(item)
                for offset, item in enumerate(
                    sorted(matches, key=lambda item: item.findtext("Key"))
                ):
                    entry.insert(index + offset, item)
    for pool in tree.xpath("/KeePassFile/Meta/CustomIcons"):
        pool[:] = sorted(pool, key=lambda icon: icon.findtext("UUID"))
    return ElementTree.canonicalize(etree.tostring(tree, encoding="unicode"))


def verify_candidate(directory, original, name):
    candidate = PyKeePass(directory / name, password=MASTER)
    entry = independent_read(candidate, EDITED_TITLE)
    field_value(entry, "Title").text = ORIGINAL_TITLE
    assert projection(candidate) == projection(original), "untouched XML differs"
    assert original.encryption_algorithm == candidate.encryption_algorithm

    before = original.kdbx.header.value.dynamic_header
    after = candidate.kdbx.header.value.dynamic_header
    assert before.compression_flags.data == after.compression_flags.data
    original_parameters = before.kdf_parameters.data.dict
    candidate_parameters = after.kdf_parameters.data.dict
    assert original_parameters.keys() == candidate_parameters.keys()
    assert all(
        original_parameters[key].value == candidate_parameters[key].value
        for key in original_parameters
        if key != "S"
    )
    assert original_parameters["S"].value != candidate_parameters["S"].value
    assert original.payload.inner_header.protected_stream_id.data == "chacha20"
    assert candidate.payload.inner_header.protected_stream_id.data == "chacha20"
    seed = candidate.payload.inner_header.protected_stream_key.data
    assert len(seed) == 64
    assert original.payload.inner_header.protected_stream_key.data != seed


def verify(directory):
    orig = PyKeePass(directory / SOURCE, password=MASTER)
    independent_read(orig, ORIGINAL_TITLE)
    standard = PyKeePass(directory / STANDARD_KEY, password=MASTER)
    independent_read(standard, ORIGINAL_TITLE)
    assert len(standard.payload.inner_header.protected_stream_key.data) == 64
    assert len(orig.payload.inner_header.protected_stream_key.data) == 32
    assert projection(standard) == projection(orig)
    verify_candidate(directory, standard, STANDARD_CANDIDATE)
    print(
        "PASS PyKeePass 64-byte source and title-only candidate; untouched XML, flags, bytes and references"
    )
    verify_candidate(directory, orig, CANDIDATE)
    print(
        "PASS PyKeePass legacy 32-byte source and title-only candidate with a new 64-byte seed"
    )

    native = PyKeePass(directory / REVERSE, password=MASTER)
    assert native.version == (4, 1)
    assert native.payload.inner_header.protected_stream_id.data == "chacha20"
    assert len(native.payload.inner_header.protected_stream_key.data) == 64
    [entry] = native.tree.xpath("Root/Group/Group[Name='Household']/Entry")
    assert_field(entry, "Title", "Edited service")
    assert_field(entry, "Email", "synthetic@example.invalid")
    assert_field(entry, "Recovery reference", "dummy 東京", True)
    assert_field(entry, "Notes", "first synthetic line\nsecond synthetic line", True)
    assert_field(entry, "Password", "current synthetic value", True)
    assert_field(entry.find("History/Entry"), "Password", "older synthetic value", True)
    assert entry.findtext("Tags") == "entry-sentinel"
    assert entry.getparent().findtext("Tags") == "group-sentinel"
    assert entry.findtext("Times/Expires") == "True"
    assert entry.findtext("Times/UsageCount") == "17"
    assert entry.findtext("PreviousParentGroup") == identifier(0x101)
    assert attachment_map(entry) == {"fixture.bin": "0"}
    assert_binaries(native, [b"\x01" + NATIVE_BINARY])
    assert_icon(native, entry, "Synthetic icon")
    assert native.tree.findtext("Meta/CustomData/Item/Value") == "opaque-app-data"
    assert native.tree.findtext("Root/DeletedObjects/DeletedObject/UUID") == identifier(
        0x200
    )
    print("PASS PyKeePass reopened CommonSafe-authored rich KDBX 4.1")


def verify_entry_fields(directory):
    before = PyKeePass(directory / "strongbox-fields-original.kdbx", password=MASTER)
    after = PyKeePass(directory / "strongbox-fields-candidate.kdbx", password=MASTER)
    assert before.version == after.version == (4, 1)
    selected = "Root/Group/Entry[String[Key='Title']/Value='Synthetic selected']"
    [original] = before.tree.xpath(selected)
    [updated] = after.tree.xpath(selected)
    assert original.findtext("UUID") == updated.findtext("UUID")
    assert original.findtext("Tags") == "favorite;Household"
    assert updated.findtext("Tags") == "favorite;Household;Favorite"
    assert_field(original, "Email", "old@example.invalid", True)
    assert_field(updated, "Email", "mail+test@example.invalid", True)
    assert_field(updated, "email", "literal-other@example.invalid")
    assert_field(updated, "Unrelated", "synthetic protected marker", True)
    assert_binaries(before, [bytes([1, 7, 0, 255])])
    assert_binaries(after, [bytes([1, 7, 0, 255])])
    prior_live = deepcopy(original)
    prior_live.remove(prior_live.find("History"))
    history = updated.find("History")
    assert len(history) == 2
    recorded = deepcopy(history[0])
    assert project_tree(etree.ElementTree(recorded)) == project_tree(
        etree.ElementTree(prior_live)
    )
    assert attachment_map(recorded) == attachment_map(updated) == {"sample.bin": "0"}
    # Normalize the two intended changes and the one added history record
    # before comparing the entire file, including the pre-existing history.
    updated.find("Tags").text = original.findtext("Tags")
    field_value(updated, "Email").text = field_value(original, "Email").text
    history.remove(history[0])
    assert projection(before) == projection(after)
    print(
        "PASS Strongbox KDBX field conventions: exact favorite, protected email, prior version and unchanged rich metadata"
    )


def verify_icons(directory):
    before = PyKeePass(directory / "icons-original.kdbx", password=MASTER)
    built_in = PyKeePass(directory / "icons-built-in.kdbx", password=MASTER)
    after = PyKeePass(directory / "icons-edited.kdbx", password=MASTER)
    assert before.version == built_in.version == after.version == (4, 1)
    selected = "Root/Group/Entry[String[Key='Title']/Value='Synthetic icon entry']"
    [original] = before.tree.xpath(selected)
    [integer] = built_in.tree.xpath(selected)
    [updated] = after.tree.xpath(selected)
    old = original.findtext("CustomIconUUID")
    new = updated.findtext("CustomIconUUID")
    assert old and new and old != new
    assert integer.findtext("IconID") == "68" and integer.find("CustomIconUUID") is None

    expected_pool = {
        old: (
            "Synthetic original icon",
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC",
        ),
        new: (
            "Synthetic chosen icon",
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYPgPAAEDAQAIicLsAAAAAElFTkSuQmCC",
        ),
    }
    for db in (before, built_in, after):
        icons = db.tree.xpath("Meta/CustomIcons/Icon")
        assert len(icons) == 2
        assert {
            icon.findtext("UUID"): (icon.findtext("Name"), icon.findtext("Data"))
            for icon in icons
        } == expected_pool
        assert db.tree.findtext("Root/Group/CustomIconUUID") == old
        [sibling] = db.tree.xpath(
            "Root/Group/Entry[String[Key='Title']/Value='Synthetic sibling']"
        )
        assert sibling.findtext("CustomIconUUID") == new
        assert_binaries(db, [bytes([1, 7, 0, 255])])

    history = updated.find("History")
    assert len(history) == 4
    assert (
        history[0].find("IconID") is None and history[0].find("CustomIconUUID") is None
    )
    assert (
        history[1].findtext("IconID") == "68"
        and history[1].find("CustomIconUUID") is None
    )
    assert history[2].findtext("CustomIconUUID") == old
    assert history[3].findtext("CustomIconUUID") == old
    baseline_entry = deepcopy(original)
    baseline_entry.remove(baseline_entry.find("History"))
    for position, version in enumerate(list(history)[:3]):
        assert attachment_map(version) == attachment_map(original)
        expected = deepcopy(baseline_entry)
        if position < 2:
            previous_icon = expected.find("CustomIconUUID")
            if position == 0:
                expected.remove(previous_icon)
            else:
                previous_icon.tag = "IconID"
                previous_icon.text = "68"
        assert project_tree(etree.ElementTree(deepcopy(version))) == project_tree(
            etree.ElementTree(expected)
        )
    assert_field(updated, "Email", "preserved@example.invalid", True)
    assert updated.findtext("Tags") == "Favorite"

    # Restore only the intended fields and remove the expected three new
    # snapshots from the comparison tree. The original cipher files are immutable.
    updated.find("CustomIconUUID").text = old
    updated.remove(updated.find("Tags"))
    del history[:3]
    assert projection(before) == projection(after), "untouched XML differs"
    print(
        "PASS built-in ID, clear and custom UUID; exact icon pool, history, attachment and untouched XML"
    )


def verify_keeagent(directory):
    before = PyKeePass(directory / "keeagent-original.kdbx", password=MASTER)
    after = PyKeePass(directory / "keeagent-edited.kdbx", password=MASTER)
    key_name = "synthetic & opaque.bin"

    def inspect_fixture(db, title, history_count):
        assert db.version == (4, 1)
        [entry] = db.tree.xpath(
            "Root/Group/Entry[String[Key='Title']/Value=$name]", name=title
        )
        refs = attachment_map(entry)
        assert set(refs) == {"KeeAgent.settings", key_name, "unrelated.bin"}
        assert len(set(refs.values())) == 3
        pool = [bytes(binary.data) for binary in db.payload.inner_header.binary]
        settings = pool[int(refs["KeeAgent.settings"])]
        assert settings.startswith(b"\x01\xff\xfe")
        xml = ElementTree.fromstring(settings[1:].decode("utf-16"))
        assert xml.tag == "EntrySettings"
        assert xml.findtext("AllowUseOfSshKey") == "true"
        assert xml.findtext("Location/SelectedType") == "attachment"
        assert xml.findtext("Location/AttachmentName") == key_name
        assert xml.findtext("Location/SaveAttachmentToTempFile") == "false"
        assert xml.findtext("Location/FileName") in ("", None)
        assert pool[int(refs[key_name])] == b"\x01\x00synthetic inert payload\xff"
        assert pool[int(refs["unrelated.bin"])] == bytes([0, 17, 0, 255])
        [malformed] = db.tree.xpath(
            "Root/Group/Entry[String[Key='Title']/Value='Synthetic unsupported entry']"
        )
        assert (
            pool[int(attachment_map(malformed)["KeeAgent.settings"])]
            == b"\x01<EntrySettings/>"
        )
        history = entry.findall("History/Entry")
        assert len(history) == history_count
        assert all(attachment_map(version) == refs for version in history)
        return entry, pool

    original, original_pool = inspect_fixture(before, "Synthetic paired entry", 1)
    candidate, candidate_pool = inspect_fixture(
        after, "Edited synthetic paired entry", 2
    )
    assert original_pool == candidate_pool
    assert_field(candidate.find("History/Entry"), "Title", "Synthetic paired entry")
    field_value(candidate, "Title").text = field_value(original, "Title").text
    history = candidate.find("History")
    history.remove(history[0])
    assert projection(before) == projection(after), "untouched XML differs"
    print(
        "PASS KeeAgent settings and opaque named pair; unchanged binary flags, history links and unrelated XML"
    )


PASSKEY_FIELDS = (
    ("KPEX_PASSKEY_PRIVATE_KEY", "fictional opaque live marker", True),
    ("KPEX_PASSKEY_RP_ID", "synthetic.example.invalid", False),
    ("KPEX_PASSKEY_FLAG_BE", "1", False),
    ("KPEX_PASSKEY_FLAG_BS", "0", False),
    ("kPeX_pAsSkEy_FUTURE", "fictional unknown protected marker", True),
    (" KPEX_PASSKEY_VENDOR_FLAG", "opaque vendor marker", False),
)


def generate_passkeys(directory):
    db = PyKeePass(Path(__file__).with_name(STANDARD_KEY), password=MASTER)
    entry = independent_read(db, ORIGINAL_TITLE)
    for version in (entry, entry.find("History/Entry")):
        position = version.index(version.findall("String")[-1]) + 1
        for key, text, protection in PASSKEY_FIELDS:
            field = etree.Element("String")
            node(field, "Key", key)
            node(field, "Value", text, **({"Protected": "True"} if protection else {}))
            version.insert(position, field)
            position += 1
        custom = etree.Element("CustomData")
        version.insert(version.index(version.find("QualityCheck")), custom)
        metadata = node(custom, "Item")
        node(metadata, "Key", "KPEX_PASSKEY_VENDOR_METADATA")
        node(metadata, "Value", "fictional optional metadata")
    field_value(
        entry.find("History/Entry"), "KPEX_PASSKEY_PRIVATE_KEY"
    ).text = "fictional opaque history marker"
    save_specimen(db, directory / "pykeepass-passkey.kdbx")


def inspect_passkey_fields(entry):
    versions = entry.findall("History/Entry")
    for version in (entry, *versions):
        for key, text, protection in PASSKEY_FIELDS:
            expected = (
                "fictional opaque history marker"
                if version is versions[-1] and key == "KPEX_PASSKEY_PRIVATE_KEY"
                else text
            )
            assert_field(version, key, expected, protection)
        assert (
            version.findtext(
                "CustomData/Item[Key='KPEX_PASSKEY_VENDOR_METADATA']/Value"
            )
            == "fictional optional metadata"
        )


def verify_passkeys(directory):
    imported = PyKeePass(
        Path(__file__).with_name("pykeepass-passkey.kdbx"), password=MASTER
    )
    edited = PyKeePass(
        directory / "commonsafe-edited-pykeepass-passkey.kdbx", password=MASTER
    )
    inspect_passkey_fields(independent_read(imported, ORIGINAL_TITLE))
    inspect_passkey_fields(independent_read(edited, EDITED_TITLE))
    verify_candidate(directory, imported, "commonsafe-edited-pykeepass-passkey.kdbx")

    before = PyKeePass(directory / "passkey-original.kdbx", password=MASTER)
    after = PyKeePass(directory / "passkey-edited.kdbx", password=MASTER)
    [original] = before.tree.xpath("Root/Group/Entry")
    [candidate] = after.tree.xpath("Root/Group/Entry")
    assert_field(original, "Title", "Synthetic passkey entry")
    assert_field(candidate, "Title", "Synthetic entry renamed")
    assert len(original.findall("History/Entry")) == 1
    assert len(candidate.findall("History/Entry")) == 2
    inspect_passkey_fields(original)
    inspect_passkey_fields(candidate)
    snapshot = candidate.find("History/Entry")
    assert_field(snapshot, "Title", "Synthetic passkey entry")
    field_value(candidate, "Title").text = field_value(original, "Title").text
    candidate.find("History").remove(snapshot)
    assert projection(before) == projection(after), "untouched XML differs"
    print(
        "PASS PyKeePass-author and CommonSafe-author controls; exact passkey fields, protection, optional metadata and history"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "operation",
        choices=(
            "generate",
            "verify",
            "verify-entry-fields",
            "verify-icons",
            "verify-keeagent",
            "generate-passkeys",
            "verify-passkeys",
        ),
    )
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    assert package_version("pykeepass") == "4.1.1.post1"
    {
        "generate": generate,
        "verify": verify,
        "verify-entry-fields": verify_entry_fields,
        "verify-icons": verify_icons,
        "verify-keeagent": verify_keeagent,
        "generate-passkeys": generate_passkeys,
        "verify-passkeys": verify_passkeys,
    }[args.operation](args.directory)


if __name__ == "__main__":
    main()
