"""Check that unsafe stays in platform adapters and away from review evidence."""

import subprocess
import tempfile
import unittest
from pathlib import Path

from check_unsafe_files import CAPTURE, EVIDENCE, OUTPUT_ADAPTERS, ROOT, RUNTIME, check

BLOCK = 'fn read() { unsafe { native(); } }'
MACOS = '#[cfg(target_os = "macos")] '


class UnsafeBoundary(unittest.TestCase):
    def setUp(self):
        scratch = ROOT / '.tmp/unsafe-tests'
        scratch.mkdir(parents=True, exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        subprocess.run(['git', 'init', '-q'], cwd=self.root, check=True)

    def save(self, name, source):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding='utf-8')

    def errors(self):
        return '\n'.join(check(self.root))

    def test_repository_matches_the_boundary(self):
        self.assertEqual(check(ROOT), [])

    def test_platform_functions_and_modules_need_no_approval(self):
        self.save(f'{RUNTIME}/lib.rs', 'mod capture; mod access; mod insert; mod playback_evidence;')
        self.save(CAPTURE, MACOS + BLOCK)
        self.save(f'{RUNTIME}/access.rs', '#[cfg(any(target_os = "macos", target_os = "ios"))] pub(crate) unsafe fn status() {}')
        self.save(f'{RUNTIME}/insert.rs', MACOS + 'mod macos;')
        self.save(f'{RUNTIME}/insert/macos.rs', '// the framework owns this pointer\n' + BLOCK)
        self.save(f'{EVIDENCE}mod.rs', 'mod output;')
        self.save(f'{EVIDENCE}output/mod.rs', 'mod native;')
        self.save(f'{EVIDENCE}output/native.rs', '#[cfg(target_os = "windows")] mod windows;')
        self.save(f'{OUTPUT_ADAPTERS}windows.rs', BLOCK)
        self.assertEqual(self.errors(), '')

    def test_a_platform_gate_does_not_turn_other_runtime_modules_into_adapters(self):
        self.save(f'{RUNTIME}/lib.rs', 'mod store; mod capture_log; ' + MACOS + 'mod audio;')
        gated = '#[cfg(target_os = "macos")] '
        for name, source in (
            (f'{RUNTIME}/store.rs', MACOS + BLOCK),
            (f'{RUNTIME}/store.rs', 'impl Store { fn open() { ' + gated + 'unsafe { native(); } } }'),
            (f'{RUNTIME}/audio.rs', BLOCK),
            (f'{RUNTIME}/capture_log.rs', MACOS + BLOCK),
            (f'{EVIDENCE}output/native.rs', MACOS + BLOCK),
        ):
            with self.subTest(name=name, source=source):
                self.save(name, source)
                self.assertIn(f'{name}:1: unsafe is forbidden here', self.errors())
                (self.root / name).unlink()
        self.save(f'{RUNTIME}/store.rs', gated + 'mod macos;')
        self.save(f'{RUNTIME}/store/macos.rs', BLOCK)
        self.assertIn(f'{RUNTIME}/store/macos.rs:1: unsafe is forbidden here', self.errors())

    def test_unsafe_without_a_named_platform_is_rejected(self):
        self.save(f'{RUNTIME}/lib.rs', 'mod capture;')
        for attribute in ('', '#[cfg(test)] ', '#[cfg(unix)] ', '#[cfg(not(target_os = "macos"))] ',
                          '#[cfg(any(target_os = "macos", test))] '):
            with self.subTest(attribute=attribute):
                self.save(CAPTURE, attribute + BLOCK)
                self.assertIn(f'{CAPTURE}:1: unsafe is forbidden here', self.errors())

    def test_functions_impls_traits_and_blocks_are_detected(self):
        self.save(f'{RUNTIME}/lib.rs', 'fn f() { unsafe { read(p); } }\nunsafe fn g() {}\nunsafe impl Send for X {}\nunsafe trait T {}')
        for line in range(1, 5):
            self.assertIn(f'lib.rs:{line}: unsafe is forbidden here', self.errors())

    def test_comments_and_rust_literals_do_not_count(self):
        self.save(f'{RUNTIME}/lib.rs', '''// unsafe {}
        /* unsafe fn f() {} /* unsafe impl Send for X {} */ */
        const A: &str = "unsafe {}";
        const B: &str = r###"unsafe {}"###;
        const C: char = 'u';''')
        self.assertEqual(self.errors(), '')

    def test_evidence_and_other_crates_cannot_use_a_platform_gate_as_permission(self):
        self.save(f'{RUNTIME}/lib.rs', 'mod playback_evidence;')
        for name in (f'{EVIDENCE}player.rs', f'{EVIDENCE}output/engine.rs', 'crates/seamone-core/src/lib.rs',
                     'app/src-tauri/src/lib.rs', 'client/src/lib.rs'):
            with self.subTest(name=name):
                self.save(name, MACOS + BLOCK)
                self.assertIn(f'{name}:1: unsafe is forbidden here', self.errors())
                (self.root / name).unlink()

    def test_capture_evidence_dependencies_and_runtime_include_are_rejected(self):
        self.save(CAPTURE, 'use crate::playback_evidence; use crate::store::Store; fn f() { include!("hidden.inc"); std::mem::transmute_copy(p); }')
        diagnostic = self.errors()
        self.assertIn('runtime include! is forbidden', diagnostic)
        self.assertIn('capture cannot access store/playback evidence', diagnostic)
        self.assertIn('cannot transmute values into review evidence', diagnostic)


if __name__ == '__main__':
    unittest.main()
