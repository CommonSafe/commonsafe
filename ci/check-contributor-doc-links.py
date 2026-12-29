"""Check simple inline relative links in the public contributor guides using Git's index.

Run with python3 ci/check-contributor-doc-links.py. Code fences and links without
a relative file path are skipped. This check does not validate anchor names.
"""

from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

DOCS = (
    "README.md",
    "CONTRIBUTING.md",
    "apple/README.md",
    "windows/README.md",
    "docs/code-quality.md",
    "docs/local-candidate-review.md",
)
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
LINK = re.compile(r'\[[^\[\]]*\]\((?:<([^<>]+)>|([^\s()<>]+))(?:[ \t]+"[^"]*")?\)')


def indexed_paths(files):
    """Include directories implied by tracked files, without walking the checkout."""
    files = set(files)
    directories = {str(parent) for file in files for parent in PurePosixPath(file).parents}
    return files | directories | {f"{directory}/" for directory in directories}


def relative_links(doc, text):
    fence = None
    for number, line in enumerate(text.splitlines(), start=1):
        match = FENCE.match(line)
        if fence:
            if match and match[1].startswith(fence) and not match[2].strip():
                fence = None
            continue
        if match:
            fence = match[1]
            continue
        for angle_path, plain_path in LINK.findall(line):
            url = urlsplit(angle_path or plain_path)
            if url.scheme or url.netloc or not url.path or url.path.startswith("/"):
                continue
            path = unquote(url.path)
            target = posixpath.normpath(posixpath.join(posixpath.dirname(doc), path))
            yield number, f"{target}/" if path.endswith("/") else target


def check_document(doc, text, targets):
    links = list(relative_links(doc, text))
    missing = [f"{doc}:{line}: missing tracked link target {target}" for line, target in links if target not in targets]
    return len(links), missing


def main():
    root = Path(__file__).resolve().parent.parent
    result = subprocess.check_output(["git", "ls-files", "-z"], cwd=root, encoding="utf-8")
    files = set(result.split("\0")) - {""}
    targets = indexed_paths(files)
    checked = total = 0
    errors = []
    for doc in DOCS:
        if doc not in files:
            if doc != "CONTRIBUTING.md":
                errors.append(f"{doc}: contributor guide is absent from the Git index")
            continue
        path = root / doc
        if not path.is_file():
            errors.append(f"{doc}: contributor guide is missing from the checkout")
            continue
        count, missing = check_document(doc, path.read_text(encoding="utf-8"), targets)
        total += count
        checked += 1
        errors.extend(missing)

    for error in errors:
        print(error, file=sys.stderr)
    print(f"Checked {total} relative links across {checked} contributor guides. {len(errors)} issue(s).")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
