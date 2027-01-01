"""Fictional fixtures for the contributor document link check."""

import runpy
import unittest
from pathlib import Path

CHECK = runpy.run_path(str(Path(__file__).with_name("check-contributor-doc-links.py")))


class ContributorDocLinksTest(unittest.TestCase):
    def test_tracked_file_directory_and_missing_target(self):
        paths = CHECK["indexed_paths"]({"docs/guide.md", "examples/fictional file.txt"})
        links = "\n".join(
            (
                "[Fictional file](../examples/fictional%20file.txt#example)",
                '[Examples folder](../examples/ "Browse examples")',
                "[Missing](../examples/missing.txt)",
            )
        )
        count, missing = CHECK["check_document"]("docs/guide.md", links, paths)
        self.assertEqual(count, 3)
        self.assertEqual(
            missing,
            ["docs/guide.md:3: missing tracked link target examples/missing.txt"],
        )

    def test_nested_guide_checks_empty_labels_and_angle_destinations(self):
        paths = CHECK["indexed_paths"](
            {"docs/examples/notes (draft).md", "docs/guide.md"}
        )
        links = "\n".join(
            (
                "Empty label: [](../guide.md)",
                "Angle destination: [Notes](<notes (draft).md>)",
                "Ordinary text with a closing bracket: ](not-a-link.md)",
            )
        )
        count, missing = CHECK["check_document"]("docs/examples/index.md", links, paths)
        self.assertEqual((count, missing), (2, []))

    def test_reports_missing_paths_in_document_order(self):
        paths = CHECK["indexed_paths"]({"docs/examples/notes.md"})
        links = "[Folder](examples/) [File](examples/notes.md) [Z](z.md) [A](a.md)"
        links += "\n[File with trailing slash](examples/notes.md/)"
        count, missing = CHECK["check_document"]("docs/guide.md", links, paths)
        self.assertEqual(count, 5)
        self.assertEqual(
            missing,
            [
                "docs/guide.md:1: missing tracked link target docs/z.md",
                "docs/guide.md:1: missing tracked link target docs/a.md",
                "docs/guide.md:2: missing tracked link target docs/examples/notes.md/",
            ],
        )

    def test_preserves_link_order_after_titles_and_incomplete_syntax(self):
        links = '[First](one.md "See [example](illustration.md)") [Unfinished]( [Next](two.md)'
        count, missing = CHECK["check_document"]("docs/guide.md", links, set())
        self.assertEqual(count, 2)
        self.assertEqual(
            missing,
            [
                "docs/guide.md:1: missing tracked link target docs/one.md",
                "docs/guide.md:1: missing tracked link target docs/two.md",
            ],
        )

    def test_skips_urls_anchor_only_links_and_fenced_examples(self):
        links = "\n".join(
            (
                "[External](https://example.com/fictional)",
                "[Fragment](#example)",
                "```md",
                "[In a backtick fence](missing.md)",
                "```",
                "~~~~",
                "~~~",
                "[In a tilde fence](missing.md)",
                "~~~~",
                "[Readme](README.md)",
            )
        )
        count, missing = CHECK["check_document"]("README.md", links, {"README.md"})
        self.assertEqual((count, missing), (1, []))


if __name__ == "__main__":
    unittest.main()
