"""Check when Actions runs and which commit its lint policy is compared with."""

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from guard_integrity import ROOT, base_commit


class GuardIntegrity(unittest.TestCase):
    def setUp(self):
        scratch = ROOT / '.tmp/integrity-tests'
        scratch.mkdir(parents=True, exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git('init', '-q')
        self.commit()

    def git(self, *args):
        return subprocess.check_output(['git', *args], cwd=self.root, stderr=subprocess.PIPE).decode().strip()

    def commit(self, *args):
        self.git('-c', 'user.name=Architecture Test', '-c', 'user.email=test@invalid',
                 '-c', 'commit.gpgsign=false', *(args or ('commit', '--allow-empty', '-qm', 'fixture')))
        return self.git('rev-parse', 'HEAD')

    def test_local_self_comparison_passes_but_ci_cannot_compare_a_commit_with_itself(self):
        head = self.git('rev-parse', 'HEAD')
        self.assertEqual(base_commit(self.root, 'HEAD', ci=False), head)
        with self.assertRaisesRegex(ValueError, 'differ from HEAD in CI'):
            base_commit(self.root, 'HEAD', ci=True)
        with self.assertRaisesRegex(ValueError, 'differ from HEAD in CI'):
            base_commit(self.root, head, ci=True)

    def test_an_unknown_base_fails_instead_of_skipping_the_comparison(self):
        for ref in ('missing-ref', '1' * 40, 'HEAD^1', '--all'):
            with self.subTest(ref=ref), self.assertRaises(subprocess.CalledProcessError):
                base_commit(self.root, ref, ci=True)

    def test_the_merged_commit_is_compared_with_develop_before_the_merge(self):
        start = self.git('rev-parse', 'HEAD')
        develop = self.commit()
        self.git('checkout', '-q', '--detach', start)
        topic = self.commit('commit', '--allow-empty', '-qm', 'topic')
        self.git('checkout', '-q', '--detach', develop)
        merged = self.commit('merge', '-q', '--no-ff', '--no-edit', topic)
        self.assertNotEqual(merged, develop)
        self.assertEqual(base_commit(self.root, merged + '^1', ci=True), develop)

    def test_actions_run_only_after_a_branch_push_or_by_hand(self):
        workflows = {path.name: path.read_text(encoding='utf-8')
                     for path in (ROOT / '.github/workflows').iterdir() if path.suffix in {'.yml', '.yaml'}}
        self.assertEqual(set(workflows), {'ci.yml', 'build.yml'})
        for name, branch in (('ci.yml', 'develop'), ('build.yml', 'main')):
            with self.subTest(workflow=name):
                source = workflows[name]
                triggers = re.search(r'^on:\n((?:[ ].*\n)+)', source, re.MULTILINE)[1]
                self.assertEqual(re.findall(r'^  (\w+):', triggers, re.MULTILINE), ['push', 'workflow_dispatch'])
                self.assertTrue(triggers.startswith(f'  push:\n    branches: [{branch}]\n  workflow_dispatch:\n'))
                self.assertNotIn('pull_request', source)

    def test_ci_compares_the_first_parent_with_full_history(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text(encoding='utf-8')
        blocks = re.split(r'^  (?=[\w-]+:$)', workflow[workflow.index('\njobs:\n'):], flags=re.MULTILINE)[1:]
        jobs = {block.partition(':')[0]: block for block in blocks}
        for name in ('lint-test', 'domain', 'macos-native-lint'):
            job = jobs[name]
            with self.subTest(job=name):
                self.assertIn('LINT_BASE_REF: ${{ github.sha }}^1', job)
                self.assertIn('fetch-depth: 0', job)


if __name__ == '__main__':
    unittest.main()
