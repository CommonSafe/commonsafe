"""Fictional code-only tests for lint-suppression guard."""

import runpy
import unittest
from pathlib import Path

HELPER = runpy.run_path(
    str(Path(__file__).with_name("check-no-new-lint-suppressions.py"))
)
added = HELPER["added_directives"]
manifest_regressions = HELPER["manifest_regressions"]


class SuppressionGuardTest(unittest.TestCase):
    def test_unchanged_or_removed_existing_directives_are_not_new(self):
        previous = "#[allow(clippy::unwrap_used)]\nfn sample() {}\n"
        self.assertFalse(added("crates/demo/src/main.rs", previous, previous))
        self.assertFalse(added("crates/demo/src/main.rs", previous, "fn sample() {}\n"))

    def test_new_rust_allow_and_expect_directives_fail(self):
        self.assertEqual(
            sum(
                added(
                    "crates/demo/src/lib.rs",
                    "",
                    "#![allow(dead_code)]\n#[expect(clippy::unwrap_used)]\n",
                ).values()
            ),
            2,
        )

    def test_multiline_and_conditional_suppressions_fail(self):
        a = "#[cfg_attr(test,\n allow(clippy::unwrap_used))]\nfn sample() {}"
        self.assertEqual(sum(added("crates/demo/src/lib.rs", "", a).values()), 1)

    def test_removing_one_allow_does_not_offset_different_new_allow(self):
        before = "#[allow(dead_code)]\nfn sample() {}"
        after = "#[allow(clippy::unwrap_used)]\nfn sample() {}"
        self.assertEqual(
            sum(added("crates/demo/src/lib.rs", before, after).values()), 1
        )

    def test_swift_new_disable_and_next_disable_fail_not_enable(self):
        before = "// swiftlint:enable identifier_name\n"
        after = (
            before
            + "// swiftlint:disable identifier_name\n// swiftlint:disable:next force_unwrapping\n"
        )
        self.assertEqual(sum(added("apple/App/Demo.swift", before, after).values()), 2)

    def test_non_suppression_attributes_and_swift_comments_pass(self):
        self.assertFalse(
            added(
                "crates/demo/src/lib.rs",
                "",
                "#[derive(Debug)]\n#[cfg_attr(test, derive(Clone))]\n",
            )
        )
        self.assertFalse(
            added(
                "apple/App/Demo.swift",
                "",
                "// ordinary comment\n// swiftlint:enable identifier_name\n",
            )
        )

    def test_new_ignored_tests_are_not_accepted(self):
        before = "#[test]\nfn demo() {}"
        self.assertEqual(
            sum(
                added("crates/demo/src/lib.rs", before, "#[ignore]\n" + before).values()
            ),
            1,
        )
        self.assertEqual(
            sum(
                added(
                    "crates/demo/src/lib.rs",
                    before,
                    '#[cfg_attr(test, ignore = "fixture")]\n' + before,
                ).values()
            ),
            1,
        )

    def test_manifest_rejects_lowered_or_removed_existing_lints(self):
        before = '[workspace.lints.clippy]\nexample = "deny"\n'
        self.assertTrue(
            manifest_regressions(before, '[workspace.lints.clippy]\nexample = "warn"\n')
        )
        self.assertTrue(manifest_regressions(before, "[workspace.lints.clippy]\n"))

    def test_manifest_rejects_new_allow_and_lost_inheritance(self):
        self.assertTrue(manifest_regressions("", '[lints.clippy]\nexample = "allow"\n'))
        self.assertTrue(
            manifest_regressions(
                "[lints]\nworkspace = true\n", "[lints]\nworkspace = false\n"
            )
        )

    def test_manifest_allows_new_or_strengthened_rule_and_unchanged_priority(self):
        self.assertFalse(
            manifest_regressions(
                '[workspace.lints.clippy]\nexample = "warn"\n',
                '[workspace.lints.clippy]\nexample = "deny"\nsecond = "deny"\n',
            )
        )
        a = '[lints.clippy]\nexample = { level = "deny", priority = -1 }\n'
        self.assertFalse(manifest_regressions(a, a))

    def test_invalid_manifest_lint_configuration_fails_closed(self):
        with self.assertRaises(ValueError):
            manifest_regressions("", "[lints.clippy]\nexample = true\n")

    def test_manifest_priority_change_requires_review(self):
        self.assertTrue(
            manifest_regressions(
                '[lints.clippy]\nexample = { level = "deny", priority = -1 }\n',
                '[lints.clippy]\nexample = { level = "deny", priority = 0 }\n',
            )
        )

    def test_duplicating_same_suppression_counts_as_new(self):
        a = "#[allow(dead_code)]\n"
        self.assertEqual(sum(added("crates/demo/src/lib.rs", a, a + a).values()), 1)


if __name__ == "__main__":
    unittest.main()
