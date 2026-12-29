# Synthetic delimited import fixtures

These bytes were copied from the CommonSafe migration planning corpus. It was generated independently with Python's standard CSV writer, using fictional credentials and reserved .invalid hostnames. `expected.json` records exact CSV values and generator hashes. The TSV contains the same header and first three data rows. The other three files test refusal of duplicate headers, inconsistent widths, and unclosed quotes. Git preserves the original file bytes.

The expected JSON also references an XLSX sample from the planning corpus. That format is outside this fixture runner's scope.
