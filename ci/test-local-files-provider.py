"""Validate fresh simulated Files readiness using disposable filesystem metadata."""

import importlib.util
import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = (
    Path(__file__).resolve().parents[1]
    / "apple/scripts/prepare-ordinary-registration-fixture.py"
)
SPEC = importlib.util.spec_from_file_location("ordinary_fixture", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
FIXTURE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(FIXTURE)


class LocalProviderTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.device = Path(temp.name) / "device"
        self.device.mkdir()
        self.root = self.device / "Containers/Shared/AppGroup"
        self.root.mkdir(parents=True)

    def provider(self, name="provider"):
        group = self.root / name
        group.mkdir()
        metadata = group / ".com.apple.mobile_container_manager.metadata.plist"
        with metadata.open("wb") as handle:
            plistlib.dump({"MCMMetadataIdentifier": FIXTURE.LOCAL_PROVIDER}, handle)
        return group / "File Provider Storage"

    def test_delayed_storage_is_retried_until_ready(self):
        storage = self.provider()
        with mock.patch.object(
            FIXTURE.time, "sleep", side_effect=lambda _: storage.mkdir()
        ):
            paths = FIXTURE.wait_for_local_download_candidates(self.device)
        storage = storage.resolve(strict=True)
        self.assertEqual(
            paths,
            [storage / FIXTURE.FILENAME, storage / "Downloads" / FIXTURE.FILENAME],
        )

    def test_missing_storage_fails_at_deadline(self):
        self.provider()
        with self.assertRaisesRegex(
            FIXTURE.LocalProviderNotReady, "storage not initialized"
        ):
            FIXTURE.wait_for_local_download_candidates(self.device, timeout=0)

    def test_provider_absence_fails_at_deadline(self):
        with self.assertRaisesRegex(
            FIXTURE.LocalProviderNotReady, "metadata not initialized"
        ):
            FIXTURE.wait_for_local_download_candidates(self.device, timeout=0)

    def test_duplicate_provider_fails_without_retry(self):
        self.provider("one")
        self.provider("two")
        with mock.patch.object(FIXTURE.time, "sleep") as sleep:
            with self.assertRaisesRegex(ValueError, "exactly one"):
                FIXTURE.wait_for_local_download_candidates(self.device)
        sleep.assert_not_called()

    def test_external_storage_fails_without_retry(self):
        storage = self.provider()
        outside = self.device.parent / "outside"
        outside.mkdir()
        storage.symlink_to(outside, target_is_directory=True)
        with mock.patch.object(FIXTURE.time, "sleep") as sleep:
            with self.assertRaisesRegex(ValueError, "inside the dedicated simulator"):
                FIXTURE.wait_for_local_download_candidates(self.device)
        sleep.assert_not_called()

    def test_read_only_check_does_not_wait(self):
        self.provider()
        with self.assertRaises(FIXTURE.LocalProviderNotReady):
            FIXTURE.local_download_candidates(self.device)


if __name__ == "__main__":
    unittest.main()
