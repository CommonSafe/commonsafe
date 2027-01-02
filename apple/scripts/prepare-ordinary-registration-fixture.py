#!/usr/bin/env python3
"""Provision one fixed fictional file in a dedicated simulator's local Files provider."""

import argparse
import hashlib
import json
import plistlib
import subprocess
import uuid
from pathlib import Path

FILENAME = "CS82-ordinary-corpus-20270101-native.kdbx"
LOCAL_PROVIDER = "group.com.apple.FileProvider.LocalStorage"


def fixture_device(udid: str) -> Path:
    result = subprocess.check_output(
        ["xcrun", "simctl", "list", "devices", "available", "-j"]
    )
    devices = json.loads(result)["devices"]
    matches = [
        item
        for runtime, rows in devices.items()
        if ".iOS-" in runtime
        for item in rows
        if item["udid"].lower() == udid.lower()
        and item["name"].startswith("CommonSafe Test ")
    ]
    if len(matches) != 1:
        raise ValueError(
            "Use an explicitly named dedicated CommonSafe Test iOS simulator"
        )
    return (
        Path.home()
        / "Library/Developer/CoreSimulator/Devices"
        / matches[0]["udid"]
        / "data"
    )


def local_download_candidates(device: Path) -> list[Path]:
    root = (device / "Containers/Shared/AppGroup").resolve(strict=True)
    providers = []
    for metadata in root.glob("*/.com.apple.mobile_container_manager.metadata.plist"):
        if metadata.is_symlink() or root not in metadata.resolve(strict=True).parents:
            continue
        with metadata.open("rb") as handle:
            identity = plistlib.load(handle).get("MCMMetadataIdentifier")
        if identity == LOCAL_PROVIDER:
            storage = (metadata.parent / "File Provider Storage").resolve(strict=True)
            if root not in storage.parents or not storage.is_dir():
                raise ValueError(
                    "Local provider must remain inside the dedicated simulator"
                )
            providers.append(storage)
    if len(providers) != 1:
        raise ValueError("Expected exactly one initialized local Files provider")
    provider = providers[0]
    return [provider / FILENAME, provider / "Downloads" / FILENAME]


def prepare_folders(parent: Path, args: argparse.Namespace) -> None:
    for wanted, folder in [
        (args.prepare_creation_folder, "CS82-creation-destination"),
        (args.prepare_edit_folder, "CS82-edit-destination"),
    ]:
        if wanted:
            target = parent / folder
            target.mkdir(mode=0o700, exist_ok=True)
            if target.is_symlink() or not target.is_dir() or any(target.iterdir()):
                raise ValueError(
                    "Expected an empty dedicated folder; refusing to overwrite or clean it"
                )
            print(f"Verified empty dedicated folder: {folder}")


def verify_created_output(parent: Path) -> None:
    """Independently authenticate the single fictional creation in a fresh test run."""
    from pykeepass import PyKeePass
    from pykeepass.exceptions import CredentialsError

    folder = parent / "CS82-creation-destination"
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("Dedicated creation folder unavailable")
    files = list(folder.glob("CS82-created-*.kdbx"))
    if len(files) != 1:
        raise ValueError(f"Expected one fictional created file, found {len(files)}")
    output = files[0]
    if output.is_symlink() or not output.is_file() or output.stat().st_size > 1048576:
        raise ValueError("Fictional created file is not an ordinary bounded local file")
    public_corpus_key = "commonsafe-corpus"
    try:
        opened = PyKeePass(str(output), password=public_corpus_key)
    except CredentialsError:
        raise ValueError(
            "Fictional created file rejected the expected corpus key"
        ) from None
    if opened.entries:
        raise ValueError("Fictional newly created vault is not empty")
    print(
        "PASS independent reader authenticated the created fictional vault; it is empty"
    )


def verify_edited_output(parent: Path, source: Path) -> None:
    """Authenticate and check the single fictional edit copy from a fresh test run."""
    from pykeepass import PyKeePass

    folder = parent / "CS82-edit-destination"
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("Dedicated edit folder unavailable")
    files = list(folder.glob("CS82-edited-copy-*.kdbx"))
    if len(files) != 1:
        raise ValueError(f"Expected one fictional edited file, found {len(files)}")
    output = files[0]
    if output.is_symlink() or not output.is_file() or output.stat().st_size > 1048576:
        raise ValueError("Fictional edited file is not an ordinary bounded local file")
    public_corpus_key = "commonsafe-corpus"
    before = PyKeePass(str(source), password=public_corpus_key)
    after = PyKeePass(str(output), password=public_corpus_key)
    original = {entry.uuid: entry for entry in before.entries}
    edited = {entry.uuid: entry for entry in after.entries}
    if original.keys() != edited.keys():
        raise ValueError("Fictional copy changed existing entry identities")
    changed = [
        identity
        for identity, entry in original.items()
        if entry.title != edited[identity].title
    ]
    if changed != [uuid.UUID("00000000-0000-0000-0000-00000000000b")]:
        raise ValueError(
            "Fictional copy did not change exactly the intended entry title"
        )
    if edited[changed[0]].title != "Café & 雪 updated":
        raise ValueError("Fictional copy did not retain the intended edited title")
    print(
        "PASS independent reader authenticated the fictional edit copy and verified entry identities and title"
    )


def verify_outputs(args: argparse.Namespace, parent: Path, source: Path) -> None:
    if args.verify_created:
        verify_created_output(parent)
    if args.verify_edited:
        verify_edited_output(parent, source)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("udid", type=lambda value: str(uuid.UUID(value)))
    parser.add_argument("--check-only", action="store_true")
    parser.add_argument("--verify-created", action="store_true")
    parser.add_argument("--verify-edited", action="store_true")
    parser.add_argument("--prepare-creation-folder", action="store_true")
    parser.add_argument("--prepare-edit-folder", action="store_true")
    args = parser.parse_args()
    source = (
        Path(__file__).resolve().parents[2]
        / "fixtures/compatibility-v1/4.1-aes-argon2id.kdbx"
    )
    fixture = source.read_bytes()
    candidates = local_download_candidates(fixture_device(args.udid))
    prepare_folders(candidates[0].parent, args)
    if args.check_only:
        output_folder = candidates[0].parent / "CS82-creation-destination"
        if output_folder.is_symlink():
            raise ValueError("Refusing a linked dedicated output folder")
        if output_folder.is_dir() and any(
            path
            for pattern in ("CS82-rejected-*", "CS83-rejected-*")
            for path in output_folder.glob(pattern)
        ):
            raise ValueError(
                "Rejected ordinary operation unexpectedly published an output"
            )
    existing = [path for path in candidates if path.exists() or path.is_symlink()]
    if len(existing) > 1:
        raise ValueError(
            "Multiple test files with the same name; choose one explicitly"
        )
    if existing:
        destination = existing[0]
        if (
            destination.is_symlink()
            or candidates[0].parent not in destination.resolve(strict=True).parents
            or destination.read_bytes() != fixture
        ):
            raise ValueError("Existing fixture differs; will not overwrite it")
    elif args.check_only:
        raise ValueError("The fictional selection fixture is not staged")
    else:
        destination = candidates[0]
        with destination.open("xb") as handle:
            handle.write(fixture)
    if destination.read_bytes() != fixture:
        raise ValueError("Staged fixture bytes differ")
    print(f"Verified {FILENAME}: SHA256 {hashlib.sha256(fixture).hexdigest()}")
    verify_outputs(args, candidates[0].parent, destination)


if __name__ == "__main__":
    main()
