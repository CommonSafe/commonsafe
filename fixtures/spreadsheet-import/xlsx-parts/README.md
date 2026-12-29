# Fictional XLSX XML parts

These exact XML bytes come from the independently generated `synthetic-multitab.xlsx` migration fixture (SHA-256 `67cd8037108f7daf2e8fbc7907084841491f1b481b0e8debe666548bd0248270`). Fixture preparation used Python's ZIP reader to verify all member CRCs and copy four explicitly named XML entries. The Rust tests receive the bytes directly, with the sheet order taken from the independently checked fixture workbook and relationships.

| Local file | ZIP member | SHA-256 |
| --- | --- | --- |
| family.xml | xl/worksheets/sheet1.xml | a04766d0a4f1ca0e29c0bf0e737bacf7c76186eb40434a0c63f6ffb0381cb094 |
| other.xml | xl/worksheets/sheet2.xml | 6039c606c8a8af09858927fff5ef014b8f8eb1c07911124fd752327d7b5e6165 |
| shared.xml | xl/sharedStrings.xml | 2cb14251778e5c8c0e09473ecd4bae94d5ba2442c11cb17646212d3126c796c4 |
| styles.xml | xl/styles.xml | 8ad401a6e7198356620608aed0d1e331755a1b974ac2942430615fcdbc7bba46 |
