"""Fictional fixtures for the contributor document link check."""

from pathlib import Path
import runpy
import unittest

CHECK = runpy.run_path(str(Path(__file__).with_name("check-contributor-doc-links.py")))


class ContributorDocLinksTest(unittest.TestCase):
    def test_tracked_file_directory_and_missing_target(self):
        paths = CHECK["indexed_paths"]({"docs/guide.md", "examples/fictional file.txt"})
        links = "\n".join((
            "[Fictional file](../examples/fictional%20file.txt#example)",
            '[Examples folder](../examples/ "Browse examples")',
            "[Missing](../examples/missing.txt)",
        ))
        count, missing = CHECK["check_document"]("docs/guide.md", links, paths)
        self.assertEqual(count, 3)
        self.assertEqual(missing, ["docs/guide.md:3: missing tracked link target examples/missing.txt"])

    def test_skips_urls_anchor_only_links_and_fenced_examples(self):
        links = "\n".join((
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
        ))
        count, missing = CHECK["check_document"]("README.md", links, {"README.md"})
        self.assertEqual((count, missing), (1, []))


if __name__ == "__main__":
    unittest.main()
