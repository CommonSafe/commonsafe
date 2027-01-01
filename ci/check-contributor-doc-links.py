"""Check simple inline relative links in the public contributor guides using Git's index.

Run with python3 ci/check-contributor-doc-links.py. Code fences and links without
a relative file path are skipped. This check does not validate anchor names.
"""

import posixpath
import subprocess
import sys
from pathlib import Path, PurePosixPath
from urllib.parse import unquote, urlsplit

DOCS = (
    "README.md",
    "CONTRIBUTING.md",
    "apple/README.md",
    "windows/README.md",
    "docs/code-quality.md",
    "docs/local-candidate-review.md",
    "docs/native-ui-style-guide.md",
    "docs/release-evidence.md",
    "docs/release-readiness.md",
)


def indexed_paths(files):
    """Include directories implied by tracked files, without walking the checkout."""
    files = set(files)
    directories = {
        str(parent) for file in files for parent in PurePosixPath(file).parents
    }
    return files | directories | {f"{directory}/" for directory in directories}


def fence_marker(line):
    content = line.lstrip(" ")
    if len(line) - len(content) > 3 or not content.startswith(("`", "~")):
        return ""
    marker = content[0]
    width = len(content) - len(content.lstrip(marker))
    return marker * width if width >= 3 else ""


def unfenced_lines(text):
    fence = ""
    for number, line in enumerate(text.splitlines(), start=1):
        marker = fence_marker(line)
        if fence:
            if marker.startswith(fence) and line.strip() == marker:
                fence = ""
        elif marker:
            fence = marker
        else:
            yield number, line


def destination_end(line, offset):
    if line.startswith(")", offset):
        return offset + 1

    # An optional double-quoted title must follow horizontal whitespace.
    title = offset
    while title < len(line) and line[title] in " \t":
        title += 1
    if title == offset or not line.startswith('"', title):
        return None
    close_quote = line.find('"', title + 1)
    if close_quote >= 0 and line.startswith(")", close_quote + 1):
        return close_quote + 2
    return None


def link_destination(line, start):
    if line.startswith("<", start):
        close_angle = line.find(">", start + 1)
        if close_angle <= start + 1:
            return None
        href = line[start + 1 : close_angle]
        if "<" in href:
            return None
        offset = close_angle + 1
    else:
        offset = start
        while (
            offset < len(line)
            and not line[offset].isspace()
            and line[offset] not in "()<>"
        ):
            offset += 1
        href = line[start:offset]
    end = destination_end(line, offset)
    if href and end is not None:
        return href, end
    return None


def inline_destinations(line):
    cursor = 0
    while (boundary := line.find("](", cursor)) != -1:
        opening = line.rfind("[", cursor, boundary)
        has_label = opening != -1 and line.find("]", opening + 1, boundary) == -1
        cursor = boundary + 2
        if not has_label:
            continue
        link = link_destination(line, cursor)
        if link is not None:
            href, cursor = link
            yield href


def relative_links(doc, text):
    directory = posixpath.dirname(doc)
    for number, line in unfenced_lines(text):
        for href in inline_destinations(line):
            url = urlsplit(href)
            if url.scheme or url.netloc or not url.path or url.path.startswith("/"):
                continue
            path = unquote(url.path)
            target = posixpath.normpath(posixpath.join(directory, path))
            yield number, f"{target}/" if path.endswith("/") else target


def check_document(doc, text, targets):
    links = list(relative_links(doc, text))
    missing = [
        f"{doc}:{line}: missing tracked link target {target}"
        for line, target in links
        if target not in targets
    ]
    return len(links), missing


def main():
    root = Path(__file__).resolve().parent.parent
    result = subprocess.check_output(
        ["git", "ls-files", "-z"], cwd=root, encoding="utf-8"
    )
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
    print(
        f"Checked {total} relative links across {checked} contributor guides. {len(errors)} issue(s)."
    )
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
