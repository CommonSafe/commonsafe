# Local coverage provenance

Use this standalone recorder to retain the denominator and file membership
behind an already saved stock LLVM JSON export. It reads only the metadata
supplied on standard input. It does not run coverage, open source files,
upload reports, or affect CI.

Provide the full Git revision, tool and version, and exact test selection.
Supply the declared paths as a JSON array separate from the stock report.
Use the same path spelling as the report for declared paths. The recorder
compares names verbatim and does not infer aliases between path spellings.
Review report paths for private information before storing or sharing an
inventory. Record diagnostics and the producer's exit status separately.
A successful provenance check does not establish that the producer ran
without warnings.

For existing `scope.json` and `stock-report.json`, this Bash example uses
`jq` to assemble the input. Substitute the actual revision and command.

```bash
set -o pipefail
jq -n --arg commit 0123456789abcdef0123456789abcdef01234567 \
  --arg tool 'cargo-llvm-cov 0.9.4 with Rust and LLVM versions recorded separately' \
  --arg selection 'library unit tests only, Release, all features' \
  --slurpfile scope scope.json --slurpfile report stock-report.json '
    if ($scope | length) != 1 or ($report | length) != 1 then
      error("expected one scope list and one stock report")
    else
      {commit: $commit, tool: $tool, test_selection: $selection,
       scope: $scope[0], report: $report[0]}
    end
  ' | python3 ci/local-coverage-provenance.py
```

The output preserves every reported file and its covered and measured line
counts, including files outside the declared scope. It checks that the
whole-report totals equal the sum of distinct file rows. A declared path
without a report row has `null` line counts and contributes to the separate
unreported file count. A reported zero stays zero. The recorder rejects
malformed evidence, duplicate paths, and inconsistent totals without printing
a provenance record. It also rejects repeated object fields and nonstandard
JSON numbers such as `NaN` in the input it receives. If a tool parses the
original report before assembly, it may discard repeated fields before the
recorder can detect them. Keep the original stock report alongside the record.

The result describes the supplied test selection and report only. It is
advisory and does not replace [the required checks](code-quality.md).

Run the fictional tests with `python3 -B ci/test-local-coverage-provenance.py`.
