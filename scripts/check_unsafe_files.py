"""Confine Rust unsafe to platform adapters and keep them away from review evidence."""

import re
import subprocess
import sys
from pathlib import Path

from check_lint_exceptions import git
from check_review_writes import RUNTIME, functions, item_attributes, module_files

ROOT = Path(__file__).resolve().parent.parent
EVIDENCE = f'{RUNTIME}/playback_evidence/'
OUTPUT_ADAPTERS = f'{EVIDENCE}output/native/'
CAPTURE = f'{RUNTIME}/capture.rs'
ADAPTERS = ('access', 'capture', 'insert')
PLATFORM_CFG = re.compile(
    r'# \[ cfg \( (?:target_os = "\w+"|any \( target_os = "\w+"(?: , target_os = "\w+")*(?: ,)? \)) \) \]'
)


def platform_adapter(name):
    """True for a runtime module that exists to call the operating system."""
    return name.startswith((OUTPUT_ADAPTERS, *(f'{RUNTIME}/{module}/' for module in ADAPTERS))) or name in {
        f'{RUNTIME}/{module}.rs' for module in ADAPTERS}


def platform_only(attributes):
    """True when an item is compiled only for operating systems it names."""
    return any(PLATFORM_CFG.fullmatch(attribute) for attribute in attributes)


def file_errors(name, source, platform_file):
    code, scopes = functions(source)
    runtime = name.startswith(f'{RUNTIME}/')
    adapter = platform_adapter(name)
    for index, token in enumerate(code):
        line = source.count('\n', 0, token.start) + 1
        if token.text == 'unsafe' and not (adapter and (
            platform_file or platform_only(item_attributes(code, index)) or any(
                scope.start <= token.start < scope.end and platform_only(scope.attributes) for scope in scopes)
        )):
            yield f'{name}:{line}: unsafe is forbidden here; keep it in a seamone-runtime platform adapter (access, capture, insert or playback_evidence/output/native) compiled for a named target_os'
        if not runtime:
            continue
        if token.text == 'include' and index + 1 < len(code) and code[index + 1].text == '!':
            yield f'{name}:{line}: runtime include! is forbidden; keep Rust code in inspected modules'
        if token.text.startswith('transmute'):
            yield f'{name}:{line}: runtime code cannot transmute values into review evidence'
        if name == CAPTURE and (
            token.text in {'playback_evidence', 'Store'}
            or (token.text == 'store' and (index == 0 or code[index - 1].text != '.'))
        ):
            yield f'{name}:{line}: capture cannot access store/playback evidence'


def check(root):
    platform = module_files(root, platform_only)
    names = set(filter(None, git(root, 'ls-files', '--cached', '--others', '--exclude-standard', '-z').split('\0')))
    diagnostics = []
    for name in sorted(names):
        path = root / name
        if path.suffix == '.rs' and path.is_file():
            diagnostics.extend(file_errors(name, path.read_text(encoding='utf-8'), name in platform))
    return diagnostics


def main():
    try:
        diagnostics = check(ROOT)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        diagnostics = [f'cannot verify the unsafe boundary: {error}']
    for diagnostic in diagnostics:
        print(diagnostic, file=sys.stderr)
    return int(bool(diagnostics))


if __name__ == '__main__':
    sys.exit(main())
