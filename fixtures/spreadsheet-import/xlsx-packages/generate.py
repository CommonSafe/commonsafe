"""Build only fictional OOXML test archives, with deterministic ZIP metadata."""

from pathlib import Path
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

HERE = Path(__file__).parent
PARTS = HERE.parent / "xlsx-parts"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
OFFICE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
RELS = "http://schemas.openxmlformats.org/package/2006/relationships"
TYPES = "http://schemas.openxmlformats.org/package/2006/content-types"
MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml."


def parts():
    file_types = {
        "doc/ledger.xml": "sheet.main",
        "doc/tabs/zeta.xml": "worksheet",
        "doc/tabs/alpha.xml": "worksheet",
        "doc/style.xml": "styles",
        "doc/text.xml": "sharedStrings",
    }
    override = "".join(
        f'<Override PartName="/{part}" ContentType="{MIME}{kind}+xml"/>'
        for part, kind in file_types.items()
    )
    workbook = (
        f'<workbook xmlns="{MAIN}" xmlns:ref="{OFFICE}"><sheets>'
        '<sheet name="Synthetic Family" sheetId="7" ref:id="family"/>'
        '<sheet name="Synthetic Other" sheetId="4" ref:id="other"/>'
        "</sheets></workbook>"
    )
    root = f'<Relationships xmlns="{RELS}"><Relationship Id="main" Type="{OFFICE}/officeDocument" Target="doc/ledger.xml"/></Relationships>'
    relationships = (
        f'<Relationships xmlns="{RELS}">'
        + "".join(
            f'<Relationship Id="{key}" Type="{OFFICE}/{kind}" Target="{target}"/>'
            for key, kind, target in [
                ("other", "worksheet", "tabs/alpha.xml"),
                ("strings", "sharedStrings", "text.xml"),
                ("family", "worksheet", "tabs/zeta.xml"),
                ("styles", "styles", "style.xml"),
            ]
        )
        + "</Relationships>"
    )
    return {
        "[Content_Types].xml": (
            f'<Types xmlns="{TYPES}">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f"{override}</Types>"
        ),
        "_rels/.rels": root,
        "doc/ledger.xml": workbook,
        "doc/_rels/ledger.xml.rels": relationships,
        "doc/tabs/alpha.xml": (PARTS / "other.xml").read_bytes(),
        "doc/tabs/zeta.xml": (PARTS / "family.xml").read_bytes(),
        "doc/style.xml": (PARTS / "styles.xml").read_bytes(),
        "doc/text.xml": (PARTS / "shared.xml").read_bytes(),
    }


def write(name, files, compression=ZIP_DEFLATED):
    with ZipFile(HERE / f"{name}.xlsx", "w", allowZip64=False) as workbook:
        for path, data in files.items():
            info = ZipInfo(path, (2026, 1, 1, 0, 0, 0))
            info.external_attr = 0o100600 << 16
            info.compress_type = compression
            workbook.writestr(info, data)


base = parts()
write("selected-deflated", base)
write("selected-stored", base, ZIP_STORED)
write("path", {**base, "../fixture.xml": b"fictional"})
write("collision", {**base, "doc/TABS/alpha.xml": b"fixture"})
write("oversized", {**base, "doc/tabs/alpha.xml": b" " * (512 * 1024 + 1)})
book_rels = "doc/_rels/ledger.xml.rels"
write(
    "external",
    {
        **base,
        book_rels: base[book_rels].replace(
            'Target="tabs/zeta.xml"',
            'TargetMode="External" Target="https://fixture.invalid/sheet.xml"',
        ),
    },
)
write(
    "target-path",
    {
        **base,
        book_rels: base[book_rels].replace(
            'Target="tabs/zeta.xml"', 'Target="../tabs/zeta.xml"'
        ),
    },
)
write(
    "macro",
    {
        **base,
        "[Content_Types].xml": base["[Content_Types].xml"].replace(
            f"{MIME}sheet.main+xml",
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        ),
    },
)
write("active", {**base, "doc/unreconciled.xml": b"fictional"})
original = base["doc/tabs/zeta.xml"]
write(
    "formula",
    {
        **base,
        "doc/tabs/zeta.xml": original.replace(
            b"1+0", b'WEBSERVICE("https://fixture.invalid")'
        ),
    },
)
write("xml", {**base, "doc/tabs/alpha.xml": b"<!DOCTYPE worksheet><worksheet/>"})
write(
    "wrong-namespace",
    {
        **base,
        "doc/ledger.xml": base["doc/ledger.xml"].replace(
            OFFICE, "urn:fixture:incorrect"
        ),
    },
)
write(
    "oversized-total",
    {
        key: b" " * (512 * 1024) if index < 5 else value
        for index, (key, value) in enumerate(base.items())
    },
)
