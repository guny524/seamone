"""Keep review evidence tied to callback-confirmed output of the current audio."""

import re
import subprocess
import sys
from pathlib import Path

from check_review_writes import RUNTIME, functions, innermost, item_attributes, runtime_sources, test_files

ROOT = Path(__file__).resolve().parent.parent
EVIDENCE = f'{RUNTIME}/playback_evidence'
CALLERS = {
    (f'{RUNTIME}/lib.rs', 'LibraryService::playback', 'prepare_review'),
    (f'{RUNTIME}/lib.rs', 'LibraryService::review', 'authorize_review'),
    (f'{EVIDENCE}/output/native.rs', 'write', 'render'),
    (f'{EVIDENCE}/output/fake.rs', 'Driver for Clock::advance', 'render'),
}
METHODS = {method for _, _, method in CALLERS}
FAKE_GATES = {'# [ cfg ( test ) ]', '# [ cfg ( any ( test , feature = "test-support" ) ) ]'}
REALTIME = {'Renderer::render', 'Renderer::publish', 'Renderer::controls',
            'Renderer::seek', 'Renderer::fail', 'write'}
BLOCKING = {'lock', 'try_lock', 'sleep', 'recv', 'recv_timeout', 'send',
            'reserve', 'reserve_exact', 'collect', 'with_capacity', 'to_vec',
            'to_owned', 'to_string', 'format', 'vec', 'now'}
ATOMIC_WRITES = re.compile(r'store|swap|update|try_update|fetch_\w+|compare_(?:exchange|exchange_weak|and_swap)')


def evidence_calls(root):
    """Yield every production use of the calls that prepare, confirm or authorize a review."""
    tests = test_files(root)
    for name in runtime_sources(root):
        source = (root / name).read_text(encoding='utf-8')
        code, scopes = functions(source, name in tests)
        for index, token in enumerate(code):
            if token.text not in METHODS or (index > 0 and code[index - 1].text == 'fn'):
                continue
            scope = innermost(scopes, token)
            if scope is not None and scope.testing:
                continue
            line = source.count('\n', 0, token.start) + 1
            yield line, (name, scope.name if scope else '<outside function>', token.text)


def caller_errors(root):
    return [f'{call[0]}:{line}: {call[1]} cannot call {call[2]}; use the runtime output entry points'
            for line, call in evidence_calls(root) if call not in CALLERS]


def fake_device_errors(source, name):
    code, _ = functions(source)
    return [f'{name}: the fake output device must stay behind cfg(test) or the test-support feature'
            for index, token in enumerate(code[:-1])
            if token.text == 'mod' and code[index + 1].text == 'fake'
            and not FAKE_GATES & set(item_attributes(code, index))]


def writes_atomic(code, index):
    """True for a method or type path that can change an atomic, including exclusive access."""
    before = ''.join(token.text for token in code[max(index - 3, 0):index])
    if ATOMIC_WRITES.fullmatch(code[index].text):
        return re.search(r'\.$|(?:^[A-Z]\w*|>)::$', before) is not None
    return (code[index].text == 'get_mut' and before.endswith('.')
            and [token.text for token in code[index + 1:index + 3]] == ['(', ')'])


def realtime_errors(source, name):
    code, scopes = functions(source)
    diagnostics = []
    for scope in scopes:
        if scope.testing or scope.name not in REALTIME:
            continue
        body = [token.text for token in scope.body]
        if any(word in BLOCKING and body[index + 1] in {'(', '!'} for index, word in enumerate(body[:-1])) or any(body[i:i + 3] == [':', ':', 'new'] for i in range(len(body) - 2)):
            diagnostics.append(f'{name}: {scope.name}: real-time callback cannot lock, block or allocate')
    for index, token in enumerate(code):
        if not writes_atomic(code, index):
            continue
        scope = innermost(scopes, token)
        if scope and scope.testing:
            continue
        if scope is None or scope.name not in {'Renderer::publish', 'build'}:
            diagnostics.append(f'{name}: only Renderer::publish or the native fault callback may write output atomics')
    return diagnostics


def evidence_sources(root):
    tests = test_files(root)
    for name in runtime_sources(root):
        if name.startswith(EVIDENCE + '/') and name not in tests:
            yield name, (root / name).read_text(encoding='utf-8')


def coverage_errors(root):
    """Fail when a rename would leave this check looking for functions that no longer exist."""
    found = {call for _, call in evidence_calls(root)}
    for name, caller, method in sorted(CALLERS - found):
        yield f'{name}: {caller} no longer calls {method}; point CALLERS at the current runtime output entry point'
    present = {scope.name for _, source in evidence_sources(root)
               for scope in functions(source)[1] if not scope.testing}
    for name in sorted(REALTIME - present):
        yield f'{EVIDENCE}: real-time function {name} was not found; point REALTIME at the current callback'


def policy_errors(root):
    diagnostics = [*caller_errors(root), *coverage_errors(root)]
    for name, source in evidence_sources(root):
        diagnostics.extend(fake_device_errors(source, name))
        diagnostics.extend(realtime_errors(source, name))
    return diagnostics


def main():
    try:
        diagnostics = policy_errors(ROOT)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        diagnostics = [f'{EVIDENCE}: cannot read the evidence boundary: {error}']
    for diagnostic in diagnostics:
        print(diagnostic, file=sys.stderr)
    return int(bool(diagnostics))


if __name__ == '__main__':
    sys.exit(main())
