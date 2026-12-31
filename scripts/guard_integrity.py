"""Resolve the lint comparison base without letting CI compare a commit with itself."""

import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def git(root, *args):
    return subprocess.check_output(['git', *args], cwd=root, stderr=subprocess.PIPE).decode()


def base_commit(root, ref, *, ci=None):
    commit = git(root, 'rev-parse', '--verify', '--end-of-options', ref + '^{commit}').strip()
    ci = os.environ.get('CI') == 'true' if ci is None else ci
    if ci and commit == git(root, 'rev-parse', 'HEAD').strip():
        raise ValueError('lint base must differ from HEAD in CI')
    return commit
