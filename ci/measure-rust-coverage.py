"""Report aggregate Rust line coverage from a successful instrumented test run.

Match raw profiles to each compiled test harness by its runtime signature;
merging profiles across differently compiled binaries can silently undercount.
The disposable signature probes are not included in the measurements.
"""

import argparse
from collections import defaultdict
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile


def select_profiles(raw, signature):
    """Select only actual run profiles for an exact runtime signature."""
    selected = [path for path in raw if path.name.rsplit('-', 1)[0] == signature]
    if not selected:
        raise ValueError('No original profiles match this test harness')
    return selected


def combine_lines(reports, root, tracked):
    """Union distinct first-party source line locations, independent of binary."""
    root = root.resolve()
    lines = defaultdict(dict)
    for report in reports:
        current = None
        for row in report.splitlines():
            if row.startswith('SF:'):
                path = (root / row[3:]).resolve()
                current = path.relative_to(root).as_posix() if path.is_relative_to(root) else None
                if (current not in tracked or not current.startswith('crates/')
                        or not current.endswith('.rs')):
                    current = None
            elif row == 'end_of_record':
                current = None
            elif current is not None and row.startswith('DA:'):
                num, hits, *_ = row[3:].split(',')
                num, hits = int(num), int(hits)
                if num <= 0 or hits < 0:
                    raise ValueError('Invalid line coverage record')
                lines[current][num] = max(lines[current].get(num, 0), hits)
    if not lines:
        raise ValueError('No tracked first-party instrumented Rust lines found')
    groupings = {
        'all_first_party_test_harnesses': lambda path: True,
        'core_src_including_inline_tests_excluding_separate_test_modules':
            lambda path: '/src/' in path and not path.endswith('_tests.rs'),
        'standalone_tests_and_examples':
            lambda path: '/tests/' in path or '/examples/' in path or path.endswith('_tests.rs'),
    }
    result = {}
    for label, predicate in groupings.items():
        selected = [values for path, values in lines.items() if predicate(path)]
        total = sum(map(len, selected))
        covered = sum(sum(value > 0 for value in values.values()) for values in selected)
        result[label] = {'files': len(selected), 'lines': total, 'covered_lines': covered,
                         'line_percent': round(100 * covered / total, 2) if total else None}
    return result


def find_harnesses(log, target):
    """Find test-mode executables in Cargo's successful artifact stream."""
    result = set()
    succeeded = False
    for line in log.read_text(encoding='utf-8').splitlines():
        if not line.startswith('{'):
            continue
        item = json.loads(line)
        if item.get('reason') == 'build-finished':
            succeeded = item.get('success') is True
        if (item.get('reason') != 'compiler-artifact' or not item.get('executable')
                or item.get('profile', {}).get('test') is not True):
            continue
        path = Path(item['executable']).resolve()
        if not path.is_relative_to(target.resolve()) or not path.is_file():
            raise ValueError('Expected harness missing from selected target directory')
        result.add(path)
    if not succeeded or not result:
        raise ValueError('Successful Cargo test artifacts required')
    return sorted(result)


def validate_test_results(log_lines, harness_count):
    """Reject partial runs, test failures and empty measurements."""
    results = [line for line in log_lines if line.startswith('test result:')]
    if len(results) != harness_count:
        raise ValueError('Incomplete regression results for test harnesses')
    passed = 0
    for line in results:
        match = re.match(r'test result: ok\. (\d+) passed; (\d+) failed;', line)
        if match is None or int(match.group(2)) != 0:
            raise ValueError('A regression result failed')
        passed += int(match.group(1))
    if passed <= 0:
        raise ValueError('No regression tests passed')
    return passed


def measure(root, target, raw_dir, cargo_log, llvm):
    harnesses = find_harnesses(cargo_log, target)
    passed = validate_test_results(cargo_log.read_text(encoding='utf-8').splitlines(), len(harnesses))
    raw = sorted(raw_dir.glob('*.profraw'))
    if not raw:
        raise ValueError('No original raw profiles')
    tracked = set(subprocess.check_output(
        ['git', '-C', str(root), 'ls-files', '-z'], text=True).split('\0'))
    reports = []
    used = set()
    with tempfile.TemporaryDirectory(prefix='commonsafe-coverage-') as temp:
        scratch = Path(temp)
        for index, harness in enumerate(harnesses):
            probe = scratch / str(index)
            probe.mkdir()
            env = dict(os.environ, LLVM_PROFILE_FILE=str(probe / '%m-%p.profraw'))
            subprocess.run([str(harness), '--list'], env=env, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, check=True, timeout=30)
            signatures = {path.name.rsplit('-', 1)[0] for path in probe.glob('*.profraw')}
            if len(signatures) != 1:
                raise ValueError('Could not determine a unique test harness signature')
            selected = select_profiles(raw, signatures.pop())
            if used.intersection(selected):
                raise ValueError('A raw profile matches more than one test harness')
            used.update(selected)
            prof = probe / 'merged.profdata'
            subprocess.run([str(llvm / 'llvm-profdata'), 'merge', '-sparse',
                            *map(str, selected), '-o', str(prof)], check=True)
            report = subprocess.run([str(llvm / 'llvm-cov'), 'export', '--format=lcov',
                                     '--instr-profile=' + str(prof), str(harness)],
                                    capture_output=True, text=True, check=True)
            if report.stderr.strip():
                raise ValueError('LLVM coverage reported a warning; no baseline emitted')
            reports.append(report.stdout)
    result = combine_lines(reports, root, tracked)
    result['inputs'] = {'test_harnesses': len(harnesses), 'tests_passed': passed, 'matched_original_raw_profiles': len(used),
                        'all_raw_profiles': len(raw),
                        'tracked_first_party_rust_files': sum(
                            path.startswith('crates/') and path.endswith('.rs') for path in tracked),
                        'excluded': 'non-test harnesses, build-time profiles and uninstrumented code'}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-root', type=Path, required=True)
    parser.add_argument('--target-dir', type=Path, required=True)
    parser.add_argument('--raw-dir', type=Path, required=True)
    parser.add_argument('--cargo-log', type=Path, required=True)
    parser.add_argument('--llvm-bin', type=Path, required=True)
    args = parser.parse_args()
    result = measure(args.source_root, args.target_dir, args.raw_dir, args.cargo_log, args.llvm_bin)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
