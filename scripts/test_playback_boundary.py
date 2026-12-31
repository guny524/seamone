"""Check who may use playback evidence and what the real-time output callback may do."""

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from check_playback_boundary import (
    CALLERS, EVIDENCE, ROOT, RUNTIME, caller_errors, coverage_errors, fake_device_errors, policy_errors, realtime_errors,
)

GATE = '#[cfg(any(test, feature = "test-support"))]'


class PlaybackBoundary(unittest.TestCase):
    def product_copy(self):
        scratch = ROOT / '.tmp/playback-tests'
        scratch.mkdir(parents=True, exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        shutil.copytree(ROOT / RUNTIME, root / RUNTIME)
        subprocess.run(['git', 'init', '-q'], cwd=root, check=True)
        return root

    def change(self, root, name, original, replacement):
        path = root / name
        source = path.read_text(encoding='utf-8')
        self.assertIn(original, source)
        path.write_text(source.replace(original, replacement, 1), encoding='utf-8')

    def test_repository_output_matches_the_boundary(self):
        self.assertEqual(policy_errors(ROOT), [])

    def test_new_public_functions_types_and_comments_need_no_approval(self):
        root = self.product_copy()
        for name in (f'{EVIDENCE}/mod.rs', f'{EVIDENCE}/player.rs', f'{RUNTIME}/lib.rs'):
            with (root / name).open('a', encoding='utf-8') as out:
                out.write('''
/// 새 공개 기능
#[derive(Clone, Copy, Default)]
pub struct Volume(pub u8);
impl Volume {
    // the device reports a percentage
    pub fn percent(self) -> u8 { self.0 }
}
''')
        self.assertEqual(policy_errors(root), [])

    def test_only_service_entry_points_and_test_scopes_may_call_evidence(self):
        root = self.product_copy()
        path = root / RUNTIME / 'lib.rs'
        original = path.read_text(encoding='utf-8')
        calls = 'p.prepare_review(store, id, rev); p.render(token); p.authorize_review(req, token);'
        path.write_text(original + 'fn bypass() { ' + calls + ' }')
        errors = policy_errors(root)
        self.assertEqual(len(errors), 3, errors)
        self.assertTrue(all('bypass cannot call' in error for error in errors))
        for allowed in ('#[cfg(test)] fn bypass() { ' + calls + ' }',
                        '#[cfg(test)] mod more_tests { fn helper() { ' + calls + ' } }',
                        'fn normal() { let _ = self.ended; other.issue(); other.authorize(); }'):
            with self.subTest(allowed=allowed):
                path.write_text(original + allowed)
                self.assertEqual(policy_errors(root), [])
        path.write_text(original + 'fn bypass() { call!(p, render); }')
        self.assertIn('cannot call render', '\n'.join(caller_errors(root)))

    def test_a_renamed_entry_point_cannot_leave_the_check_without_a_target(self):
        root = self.product_copy()
        self.assertEqual(list(coverage_errors(root)), [])
        self.change(root, f'{RUNTIME}/lib.rs', 'self.listening.authorize_review(', 'self.listening.authorize_anything(')
        self.assertIn('LibraryService::review no longer calls authorize_review', '\n'.join(policy_errors(root)))
        root = self.product_copy()
        for path in (root / EVIDENCE).rglob('*.rs'):
            path.write_text(path.read_text(encoding='utf-8').replace('fn publish(', 'fn announce('), encoding='utf-8')
        self.assertIn('real-time function Renderer::publish was not found', '\n'.join(policy_errors(root)))

    def test_fake_output_device_stays_out_of_product_builds(self):
        root = self.product_copy()
        name = f'{EVIDENCE}/output/mod.rs'
        self.assertIn((f'{EVIDENCE}/output/fake.rs', 'Driver for Clock::advance', 'render'), CALLERS)
        self.change(root, name, GATE + '\nmod fake;', 'mod fake;')
        self.assertIn('fake output device must stay behind', '\n'.join(policy_errors(root)))
        for gate in (GATE, '#[cfg(test)]'):
            self.assertEqual(fake_device_errors(gate + ' mod fake;', name), [])
        for gate in ('', '#[cfg(not(test))]', '#[cfg(any(test, unix))]', '#[cfg(feature = "desktop-whisper")]'):
            with self.subTest(gate=gate):
                self.assertTrue(fake_device_errors(gate + ' mod fake;', name))

    def test_callback_rejects_locks_allocations_and_external_progress_writes(self):
        for operation in ['self.progress.lock()', 'Vec::new()', 'vec![1]',
                          'std::thread::sleep(duration)', 'source.to_vec()']:
            with self.subTest(operation=operation):
                self.assertTrue(realtime_errors('impl Renderer { fn render() { ' + operation + '; } }', 'renderer.rs'))
        self.assertEqual(realtime_errors('impl Renderer { fn render() { output.fill(0); } fn publish() { self.progress.end.store(1, ordering); } }', 'renderer.rs'), [])
        self.assertTrue(realtime_errors('fn bypass() { self.progress.end.store(1, ordering); }', 'renderer.rs'))

    def test_every_atomic_change_outside_the_callback_is_rejected(self):
        name = f'{EVIDENCE}/output/renderer.rs'
        source = (ROOT / name).read_text(encoding='utf-8')
        self.assertEqual(realtime_errors(source, name), [])
        for method in ('store', 'swap', 'update', 'try_update', 'compare_and_swap', 'compare_exchange', 'compare_exchange_weak',
                       'fetch_add', 'fetch_sub', 'fetch_max', 'fetch_min', 'fetch_and', 'fetch_nand', 'fetch_or', 'fetch_xor',
                       'fetch_not', 'fetch_update'):
            for change in (f'self.progress.end.{method}(1, Ordering::SeqCst)',
                           f'AtomicU64::{method}(&self.progress.end, 1, Ordering::SeqCst)',
                           f'<AtomicU64>::{method}(&self.progress.end, 1, Ordering::SeqCst)',
                           f'[&self.progress.end].map(AtomicU64::{method})'):
                with self.subTest(change=change):
                    changed = source + 'impl Reader { fn finish_early(&self) { let _ = ' + change + '; } }'
                    self.assertIn('only Renderer::publish', '\n'.join(realtime_errors(changed, name)))
        exclusive = source + 'impl Reader { fn finish_early(progress: &mut Progress) { *progress.end.get_mut() = 1; } }'
        self.assertIn('only Renderer::publish', '\n'.join(realtime_errors(exclusive, name)))
        ordinary = '''use crate::store::Store;
            fn read(&mut self) { self.progress.end.load(Ordering::SeqCst); std::mem::swap(&mut a, &mut b); self.runs.get_mut(0); }'''
        self.assertEqual(realtime_errors(source + ordinary, name), [])

    def test_raw_identifiers_follow_the_same_output_policy(self):
        for change in (
            'progress.end.r#fetch_max(1, Ordering::Release)',
            'AtomicU64::r#store(&progress.end, 1, Ordering::Release)',
            '*progress.end.r#get_mut() = 1',
        ):
            with self.subTest(change=change):
                source = 'fn changed(progress: &mut Progress) { ' + change + '; }'
                self.assertIn('only Renderer::publish', '\n'.join(realtime_errors(source, 'renderer.rs')))
        for change in ('source.r#lock()', 'Vec::r#new()', 'source.r#to_vec()'):
            with self.subTest(change=change):
                source = 'impl Renderer { fn render() { ' + change + '; } }'
                self.assertIn('real-time callback cannot', '\n'.join(realtime_errors(source, 'renderer.rs')))
        self.assertEqual(realtime_errors(
            'impl Renderer { fn render() { let r#fn = 1; output.fill(r#fn); } '
            'fn r#publish() { self.progress.end.r#store(1, ordering); } }', 'renderer.rs'), [])
        self.assertEqual(realtime_errors(
            'fn read() { progress.end.r#load(Ordering::Acquire); let _ = r#"progress.end.r#store(1)"#; }',
            'renderer.rs'), [])

    def test_raw_identifiers_do_not_change_evidence_call_ownership(self):
        root = self.product_copy()
        path = root / RUNTIME / 'lib.rs'
        original = path.read_text(encoding='utf-8')
        path.write_text(original + 'fn unrelated() { p.r#render(token); }')
        self.assertIn('unrelated cannot call render', '\n'.join(policy_errors(root)))
        path.write_text(original.replace('self.listening.authorize_review(', 'self.listening.r#authorize_review(', 1))
        self.assertEqual(policy_errors(root), [])
        self.assertTrue(fake_device_errors('mod r#fake;', 'output.rs'))
        self.assertEqual(fake_device_errors(GATE + ' mod r#fake;', 'output.rs'), [])

    def test_realtime_rules_cover_every_production_evidence_module(self):
        root = self.product_copy()
        with (root / EVIDENCE / 'player.rs').open('a', encoding='utf-8') as out:
            out.write('fn finish_early(progress: &Progress) { progress.end.fetch_max(1, Ordering::Release); }')
        self.assertIn('player.rs: only Renderer::publish', '\n'.join(policy_errors(root)))


if __name__ == '__main__':
    unittest.main()
