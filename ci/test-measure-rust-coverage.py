"""Synthetic tests for the scoped coverage report."""

from pathlib import Path
import json
import runpy
import tempfile
import unittest

HELPER_PATH = Path(__file__).with_name('measure-rust-coverage.py')


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.helper = runpy.run_path(str(HELPER_PATH))

    def test_union_never_double_counts_lines_and_keeps_zero_hits(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tracked = {'crates/demo/src/lib.rs', 'crates/demo/tests/sample.rs'}
            file = root / 'crates/demo/src/lib.rs'
            fixture = root / 'crates/demo/tests/sample.rs'
            reports = [f'SF:{file}\nDA:1,3\nDA:2,0\nend_of_record\n',
                       f'SF:{file}\nDA:1,7\nDA:2,1\nDA:3,0\nend_of_record\nSF:{fixture}\nDA:1,1\nend_of_record\n']
            data = self.helper['combine_lines'](reports, root, tracked)
            self.assertEqual(data['all_first_party_test_harnesses'],
                             {'files': 2, 'lines': 4, 'covered_lines': 3, 'line_percent': 75.0})
            self.assertEqual(data['core_src_including_inline_tests_excluding_separate_test_modules'],
                             {'files': 1, 'lines': 3, 'covered_lines': 2, 'line_percent': 66.67})

    def test_untracked_and_outside_paths_are_not_reported(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            trusted = 'crates/demo/src/lib.rs'
            reports = [f'SF:{root / trusted}\nDA:1,1\nend_of_record\n'
                       f'SF:{root / "crates/demo/src/untracked.rs"}\nDA:1,0\nend_of_record\n'
                       f'SF:{root / "../outside.rs"}\nDA:1,0\nend_of_record\n']
            result = self.helper['combine_lines'](reports, root, {trusted})
            self.assertEqual(result['all_first_party_test_harnesses']['lines'], 1)
            self.assertNotIn('outside', str(result))

    def test_empty_or_invalid_tracked_report_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            trusted = 'crates/demo/src/lib.rs'
            for report in ['', f'SF:{root / trusted}\nDA:1,-1\nend_of_record\n',
                           f'SF:{root / trusted}\nDA:0,1\nend_of_record\n']:
                with self.subTest(report=report), self.assertRaises(ValueError):
                    self.helper['combine_lines']([report], root, {trusted})

    def test_only_successfully_built_test_harness_artifacts_are_selected(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            target = root / 'target'
            target.mkdir()
            harness = target / 'harness'
            harness.touch()
            nonharness = target / 'build-helper'
            nonharness.touch()
            log = root / 'cargo.log'
            artifact = {'reason': 'compiler-artifact', 'executable': str(harness),
                        'profile': {'test': True}}
            ignored = {'reason': 'compiler-artifact', 'executable': str(nonharness),
                       'profile': {'test': False}}
            finished = {'reason': 'build-finished', 'success': True}
            log.write_text('\n'.join(map(json.dumps, [artifact, artifact, ignored, finished])))
            self.assertEqual(self.helper['find_harnesses'](log, target), [harness.resolve()])
            for invalid in [[artifact], [artifact, dict(finished, success=False)],
                            [dict(artifact, executable=str(root / 'outside')), finished]]:
                log.write_text('\n'.join(map(json.dumps, invalid)))
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    self.helper['find_harnesses'](log, target)

    def test_regression_result_requires_every_harness_success(self):
        good = ['test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;',
                'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;']
        self.assertEqual(self.helper['validate_test_results'](good, 2), 2)
        for rows in [good[:1], [good[0].replace('0 failed', '1 failed'), good[1]],
                     [good[0].replace('2 passed', '0 passed'), good[1]],
                     [good[0].replace('ok.', 'FAILED.'), good[1]]]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.helper['validate_test_results'](rows, 2)

    def test_runner_manifest_identifies_primary_profile_and_ignores_child_other_binary(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            harness = root / 'target' / 'test-harness'
            run = root / 'harness.0001'
            run.mkdir()
            (run / 'name').write_text('test-harness\n')
            (run / 'pid').write_text('321\n')
            primary = run / '123_0-321.profraw'
            matching_child = run / '123_0-322.profraw'
            other = run / '456_0-323.profraw'
            for file in (primary, matching_child, other):
                file.touch()
            selected = self.helper['read_harness_runs'](root, [harness])
            self.assertEqual(selected[harness], sorted([primary, matching_child]))
            primary.unlink()
            with self.assertRaises(ValueError):
                self.helper['read_harness_runs'](root, [harness])

    def test_tracked_manifest_is_nul_terminated_and_checkout_relative(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'tracked-files'
            path.write_bytes(b'crates/demo/src/lib.rs\0README.md\0')
            self.assertEqual(self.helper['read_tracked_manifest'](path),
                             {'crates/demo/src/lib.rs', 'README.md'})
            for invalid in [b'', b'crates/demo/src/lib.rs', b'../outside.rs\0',
                            b'/absolute.rs\0', b'crates//demo.rs\0', b'./README.md\0']:
                path.write_bytes(invalid)
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    self.helper['read_tracked_manifest'](path)

    def test_profile_selection_is_exact_and_requires_matches(self):
        raw = [Path('123_0-12.profraw'), Path('123_0-45.profraw'),
               Path('1234_0-12.profraw'), Path('7_0-12.profraw')]
        self.assertEqual(self.helper['select_profiles'](raw, '123_0'), raw[:2])
        with self.assertRaises(ValueError):
            self.helper['select_profiles'](raw, '123_1')


if __name__ == '__main__':
    unittest.main()
