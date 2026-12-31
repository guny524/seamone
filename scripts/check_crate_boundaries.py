"""Check Cargo dependencies and the host and UI boundaries."""

import json
import re
import subprocess
import sys
from pathlib import Path
from html.parser import HTMLParser

from rust_tokens import enclosing_attribute, module_path_attribute, tokens
from check_review_writes import (
    block_statements, closing_brackets, contains, functions, innermost, outline, split_outside_brackets, string_value,
)
from ui_entry import UI_DIST, UI_INDEX, tauri_config_errors, trunk_config_errors, trunk_entry_errors


WORKSPACE_IMPORTS = {
    "seamone-core": set(),
    "seamone-fl-contract": set(),
    "seamone-client": {"seamone-fl-contract"},
    "seamone-server": {"seamone-fl-contract"},
    "seamone-ui": {"seamone-core"},
    "seamone-asr": {"seamone-core"},
    "seamone-runtime": {"seamone-core", "seamone-asr", "seamone-client"},
    "seamone": {"seamone-core", "seamone-runtime"},
}


APP_COMMON_IMPORTS = {"seamone", "seamone-core", "seamone-runtime", "seamone-fl-contract"}
COMPONENT_IMPORTS = {
    "desktop": {"desktop", "client", *APP_COMMON_IMPORTS},
    "phone": {"phone", "client", *APP_COMMON_IMPORTS},
    "client": {"client", "seamone-core", "seamone-fl-contract"},
    "server": {"server", "seamone-fl-contract"},
}


FL_ROUND_PATHS = {
    "seamone-fl-contract": "crates/seamone-fl-contract",
    "seamone-client": "client",
    "seamone-server": "server",
}


ADAPTER_OWNERS = {
    "cpal": "seamone-runtime",
    "rusqlite": "seamone-runtime",
    "symphonia": "seamone-runtime",
    "hound": "seamone-runtime",
    "rtrb": "seamone-runtime",
    "block2": "seamone-runtime",
    "objc2": "seamone-runtime",
    "objc2-av-foundation": "seamone-runtime",
    "tauri": "seamone",
    "whisper-rs": "seamone-asr",
    "leptos": "seamone-ui",
    "web-sys": "seamone-ui",
    "wasm-bindgen": "seamone-ui",
}

HOST_NORMAL = {"seamone-core", "seamone-runtime", "serde", "serde_json", "tauri"}


WEB_OUTPUT_FEATURES = {'HtmlAudioElement', 'HtmlMediaElement', 'HtmlVideoElement',
                       'AudioContext', 'BaseAudioContext', 'AudioBufferSourceNode',
                       'OscillatorNode', 'AudioWorkletNode'}


MEDIA_TAGS = {'audio', 'video', 'iframe', 'embed', 'object'}
UI_IPC_BRIDGE = Path('src/api/tauri.rs')
TAURI_IPC_GLOBAL = re.compile(r'\b(?:__TAURI__|__TAURI_INTERNALS__)\b')
UI_IPC_ERROR = 'direct Tauri access is forbidden; use crate::api::call_typed and seamone_core::ipc::command'
HOST_IPC_ADAPTER = Path('src/ipc.rs')
HOST_REGISTRATION_NAMES = {'invoke_handler', 'generate_handler', 'extend_api'}
HOST_IPC_ERROR = 'Tauri command registration belongs in src/ipc.rs; add commands to the shared IPC catalog'
HOST_START_ERROR = ('run() must build the app from register_commands(builder) imported from src/ipc.rs '
                    'and run it in the same unconditional statement, without returning or exiting before it')
METHOD_CALL = r' \. \w+(?: : : <[^;()]*>)? \( \)'
START_CHAIN = re.compile(rf'register_commands \( \)(?:{METHOD_CALL})* \. build \( \)(?:{METHOD_CALL}| \?)* \. run \( \)(?: ;)?')
REGISTRATION = re.compile(rf'\w+(?:{METHOD_CALL})* \. invoke_handler \( \)(?:{METHOD_CALL})*')
WINDOW_CHECK = re.compile(r'(?:crate : : )?commands : : trusted(?: : : <[^;()]*>)? \( \) \? ;')
CAPTURE_CONDITION = ['#', '[', 'cfg', '(', 'native_capture', ')', ']']
TYPED_COMMAND = ('seamone_core', 'ipc', 'TypedCommand')
SHARED_COMMANDS = ('seamone_core', 'ipc', 'command')
TYPE_ITEMS = {'mod', 'struct', 'enum', 'union', 'trait', 'type'}


def media_literal(value):
    lowered = value.lower()
    return lowered in {'audio', 'video'} or 'data:audio' in lowered or 'data:video' in lowered


def ui_html_errors(source, *, check_ipc=True):
    class Page(HTMLParser):
        def __init__(self):
            super().__init__()
            self.errors = []
            self.script = False

        def handle_starttag(self, tag, attrs):
            self.script = tag == 'script'
            if tag in MEDIA_TAGS:
                self.errors.append('UI media elements are forbidden; use runtime output')
            if any(media_literal(value) for _, value in attrs if value is not None):
                self.errors.append('UI media URL is forbidden; use runtime output')
            if check_ipc and any(TAURI_IPC_GLOBAL.search(value) for _, value in attrs if value is not None):
                self.errors.append(UI_IPC_ERROR)

        def handle_endtag(self, tag):
            if tag == 'script':
                self.script = False

        def handle_data(self, data):
            if self.script and re.search(r'\b(?:Audio|AudioContext|BaseAudioContext|AudioWorkletNode)\b|data:(?:audio|video)', data, re.I):
                self.errors.append('UI media JavaScript is forbidden; use runtime output')
            if check_ipc and self.script and TAURI_IPC_GLOBAL.search(data):
                self.errors.append(UI_IPC_ERROR)

    page = Page()
    page.feed(source)
    return page.errors


def ui_output_errors(source):
    code = list(tokens(source))
    for index, token in enumerate(code):
        if token.text in WEB_OUTPUT_FEATURES | {'Audio'}:
            yield 'UI media API is forbidden; use runtime play_recording/control_playback/get_playback_status'
        if token.text in MEDIA_TAGS and index and code[index - 1].text in {'<', ':'}:
            yield 'UI media elements are forbidden; use runtime output'
        literal = string_value(token)
        if literal is not None and (media_literal(literal) or ui_html_errors(literal, check_ipc=False) or re.search(r'\b(?:Audio|AudioContext|BaseAudioContext|AudioWorkletNode)\b', literal)):
            yield 'UI media markup or JavaScript is forbidden; use runtime output'


def macro_invocation_at(code, index):
    return (
        index + 1 < len(code)
        and code[index].text == '!'
        and code[index + 1].text in {'(', '[', '{'}
    )


def source_loading_error(code, index, layer):
    token = code[index].text
    following = code[index + 1].text if index + 1 < len(code) else None
    include_alias = following == 'as' and index > 0 and code[index - 1].text in {':', '{', ','}
    if token == 'include' and (include_alias or macro_invocation_at(code, index + 1)):
        return f'{layer} source cannot use include!; declare a module under src'
    if token == 'path' and following == '=' and module_path_attribute(code, index):
        return f'{layer} source cannot override a module path; declare a module under src'
    if token == '$' and (enclosing_attribute(code, index) is not None or macro_invocation_at(code, index + 2)):
        return f'{layer} macro variables cannot choose a Rust attribute or invoke a macro; declare a module under src'
    return None


def namespace_entry(code, index):
    """True for a name listed in a wasm_bindgen js_namespace array."""
    while index and (code[index].text == ',' or string_value(code[index]) is not None):
        index -= 1
    return [token.text for token in code[max(index - 2, 0):index + 1]] == ['js_namespace', '=', '[']


def type_names(code):
    """Map each imported or declared type name to every path it may stand for."""
    found = {}

    def read_use(index, path):
        while code[index].text == ':':
            index += 1
        if code[index].text == '{':
            index += 1
            while code[index].text != '}':
                index = read_use(index, path)
                index += code[index].text == ','
            return index + 1
        path = (*path, code[index].text)
        if code[index + 1].text == ':':
            return read_use(index + 1, path)
        target = path[:-1] if path[-1] == 'self' else path
        renamed = code[index + 1].text == 'as'
        found.setdefault(code[index + 2].text if renamed else target[-1], set()).add(target)
        return index + (3 if renamed else 1)

    for index, token in enumerate(code[:-1]):
        if token.text == 'use':
            read_use(index + 1, ())
        elif token.text in TYPE_ITEMS:
            found.setdefault(code[index + 1].text, set()).add(('crate', code[index + 1].text))
    return found


def resolved_path(texts, names):
    """Expand the first name of a Rust path, or return nothing when its meaning is unclear."""
    text = ''.join(texts)
    if not re.fullmatch(r'(?:::)?\w+(?:::\w+)*', text):
        return ()
    first, *rest = text.removeprefix('::').split('::')
    targets = names.get(first, {(first,)})
    return (*next(iter(targets)), *rest) if len(targets) == 1 else ()


def bound_to_typed_command(header, name, names):
    """True when a generic parameter of this function requires the shared TypedCommand."""
    texts = [token.text for token in header]
    for index in range(1, len(texts) - 2):
        if texts[index:index + 2] != [name, ':'] or texts[index + 2] == ':' or texts[index - 1] not in {'<', ',', 'where'}:
            continue
        depth, bounds = 0, [[]]
        for text in texts[index + 2:]:
            if depth == 0 and text in {',', '>'}:
                break
            depth += (text == '<') - (text == '>')
            if depth == 0 and text == '+':
                bounds.append([])
            else:
                bounds[-1].append(text)
        if any(resolved_path(bound, names) == TYPED_COMMAND for bound in bounds):
            return True
    return False


def shared_command_name(argument, scope, names):
    """True for the NAME of a shared IPC command, given directly or through a TypedCommand parameter."""
    owner = argument[:-3]
    if argument[-3:] != [':', ':', 'NAME'] or not owner:
        return False
    if owner[0] == '<' and owner[-1] == '>' and 'as' in owner:
        return resolved_path(owner[len(owner) - owner[::-1].index('as'):-1], names) == TYPED_COMMAND
    if len(owner) == 1 and owner[0] not in names:
        return scope is not None and bound_to_typed_command(scope.header, owner[0], names)
    path = resolved_path(owner, names)
    return path[:-1] == SHARED_COMMANDS


def ui_bridge_errors(source):
    """Keep the private Tauri binding callable only with a typed command name."""
    code = list(tokens(source, normalize_raw_identifiers=True))
    closing = closing_brackets(code)
    names, scopes = type_names(code), functions(source)[1]
    bindings, blocks = set(), []
    for index, token in enumerate(code[:-2]):
        opening = index + (1 if string_value(code[index + 1]) is None else 2)
        if token.text != 'extern' or code[opening].text != '{':
            continue
        blocks.append((opening, closing[opening]))
        for item in range(opening + 1, closing[opening]):
            if code[item].text == 'fn':
                bindings.add(code[item + 1].text)
            elif code[item].text == 'pub':
                line = source.count('\n', 0, code[item].start) + 1
                yield f'{line}: the Tauri binding must stay private to call_typed'
    for index, token in enumerate(code):
        error = source_loading_error(code, index, 'UI')
        value = string_value(token)
        if (error is None and TAURI_IPC_GLOBAL.search(token.text if value is None else value)
                and not (namespace_entry(code, index) and any(start < index < end for start, end in blocks))):
            error = UI_IPC_ERROR
        if error is None and token.text in bindings and code[index - 1].text != 'fn':
            called = index + 1 in closing and code[index + 1].text == '('
            arguments = split_outside_brackets(code[index + 2:closing[index + 1]], ',') if called else [[]]
            if not shared_command_name([item.text for item in arguments[0]], innermost(scopes, token), names):
                error = 'the Tauri binding accepts only a typed command NAME; add commands to the shared IPC catalog'
        if error is not None:
            line = source.count('\n', 0, token.start) + 1
            yield f'{line}: {error}'


def ui_ipc_errors(path, source):
    if path == UI_IPC_BRIDGE:
        yield from ui_bridge_errors(source)
        return
    code = list(tokens(source, normalize_raw_identifiers=True))
    for index, token in enumerate(code):
        error = source_loading_error(code, index, 'UI')
        if error is None:
            value = string_value(token)
            if not TAURI_IPC_GLOBAL.search(token.text if value is None else value):
                continue
            error = UI_IPC_ERROR
        line = source.count('\n', 0, token.start) + 1
        yield f'{line}: {error}'


def host_ipc_errors(source):
    code = list(tokens(source, normalize_raw_identifiers=True))
    for index, token in enumerate(code):
        error = source_loading_error(code, index, 'host')
        if token.text in HOST_REGISTRATION_NAMES or (
            token.text == 'command' and enclosing_attribute(code, index) is not None
        ):
            error = HOST_IPC_ERROR
        if token.text == 'register_commands' and index and code[index - 1].text in {'fn', 'as', 'let', 'mut', 'const', 'static'}:
            error = HOST_START_ERROR
        if error is not None:
            line = source.count('\n', 0, token.start) + 1
            yield f'{line}: {error}'


def checks_window_first(body):
    """True when the window check always runs before the generated handler reaches its command."""
    checked = False
    for statement in block_statements(body):
        texts = [token.text for token in statement]
        if contains(texts, 'commands', ':', ':', '$'):
            return checked
        checked = checked or (WINDOW_CHECK.fullmatch(outline(statement)) is not None
                              and texts[-6:] == ['(', '&', 'window', ')', '?', ';'])
    return False


def catalog_registrations(code):
    """List the repetitions that register every handler variable of the shared catalog macro."""
    texts, closing = [token.text for token in code], closing_brackets(code)
    expected = []
    for group, condition in (('shared', []), ('desktop_capture', CAPTURE_CONDITION)):
        for index in range(len(code) - 1):
            if texts[index] != group or texts[index + 1] != '{':
                continue
            matcher = texts[index + 2:closing.get(index + 1, index + 2)]
            expected.extend([*condition, '$', matcher[item + 3]] for item in range(len(matcher) - 5)
                            if matcher[item:item + 3] == ['=', '>', '$'] and matcher[item + 4:item + 6] == [':', 'ident'])
    return expected


def repetitions(code):
    """List what each direct macro repetition repeats, without its separators."""
    closing, found, index = closing_brackets(code), [], 0
    while index < len(code):
        if code[index].text == '$' and index + 1 in closing:
            found.append([token.text for token in code[index + 2:closing[index + 1]] if token.text != ','])
            index += 1
        index = closing.get(index, index) + 1
    return found


def expands_shared_catalog(code):
    """True when only an unconditional call of the shared catalog expands the macro that defines register_commands."""
    texts, closing = [token.text for token in code], closing_brackets(code)
    macros = [texts[index + 2] for index in range(len(code) - 3)
              if texts[index:index + 2] == ['macro_rules', '!'] and index + 3 in closing
              and contains(texts[index + 3:closing[index + 3]], 'fn', 'register_commands')]
    if len(macros) != 1 or texts.count(macros[0]) != 2 or texts.count('register_commands') != 1:
        return False
    call, index = ['seamone_core', ':', ':', 'with_ipc_commands', '!', '(', macros[0], ')', ';'], 0
    while index < len(code):
        if texts[index:index + len(call)] == call:
            return index == 0 or texts[index - 1] in {';', '}'}
        index = closing.get(index, index) + 1
    return False


def host_adapter_errors(source):
    """Require every registered handler to come from the shared catalog and check its window first."""
    code = list(tokens(source, normalize_raw_identifiers=True))
    texts = [token.text for token in code]
    closing = closing_brackets(code)
    for index, token in enumerate(code):
        error = source_loading_error(code, index, 'host') if token.text != '$' else None
        if token.text == 'extend_api':
            error = HOST_IPC_ERROR
        elif token.text == 'command' and enclosing_attribute(code, index) is not None:
            handler = next((item for item in range(index, len(code)) if texts[item] == 'fn'), None)
            if handler is None or texts[handler + 1] != '$':
                error = 'Tauri handlers must be generated from the shared IPC catalog'
            else:
                opening = texts.index('{', handler)
                if not checks_window_first(code[opening + 1:closing.get(opening, len(code))]):
                    error = 'each generated handler must call commands::trusted(&window)? before its command'
        elif token.text == 'generate_handler' and closing.get(index + 2):
            item = index + 3
            while item < closing[index + 2]:
                if texts[item] == '#' and texts[item + 1] == '[':
                    item = closing[item + 1]
                elif re.fullmatch(r'[A-Za-z_]\w*', texts[item]) and texts[item - 1] != '$':
                    error = 'generate_handler! accepts only handlers from the shared IPC catalog'
                item += 1
            expected = catalog_registrations(code)
            registered = repetitions(code[index + 3:closing[index + 2]])
            if error is None and (len(expected) != 2 or sorted(registered) != sorted(expected)):
                error = 'generate_handler! must register every shared and desktop_capture handler under its catalog condition'
        if error is not None:
            line = source.count('\n', 0, token.start) + 1
            yield f'{line}: {error}'
    registration = [scope for scope in functions(source)[1] if scope.name == 'register_commands' and not scope.testing]
    result = block_statements(registration[0].body)[-1:] if len(registration) == 1 else []
    if (not result or 'return' in [token.text for token in registration[0].body] or not REGISTRATION.fullmatch(outline(result[0]))
            or not contains([token.text for token in result[0]], 'invoke_handler', '(', 'tauri', ':', ':', 'generate_handler', '!')
            or texts.count('invoke_handler') != 1 or not expands_shared_catalog(code)):
        yield 'register_commands must register the shared IPC catalog through with_ipc_commands! and invoke_handler'


def deferred_bodies(code):
    """List the closure, async and nested function bodies, whose exits do not leave the surrounding function."""
    texts, closing, found = [token.text for token in code], closing_brackets(code), []
    for index, text in enumerate(texts):
        previous = texts[index - 1] if index else None
        if text == '|':
            enclosing = max((start for start, end in closing.items() if start < index < end), default=None)
            argument = previous == ',' and enclosing is not None and texts[enclosing] != '{'
            if not argument and previous not in {'(', '=', 'move', 'async'}:
                continue
            body = index + len(split_outside_brackets(code[index + 1:], '|')[0]) + 2
            if texts[body:body + 2] != ['-', '>']:
                rest = split_outside_brackets(code[body:closing.get(enclosing, len(code))], ',')[0]
                found.append((body, body + len(split_outside_brackets(rest, ';')[0])))
                continue
        elif text == 'fn' and re.fullmatch(r'[A-Za-z_]\w*', ''.join(texts[index + 1:index + 2])):
            body = index
        elif text == 'async':
            body = index + 1 + (texts[index + 1:index + 2] == ['move'])
            if texts[body:body + 1] != ['{']:
                continue
        else:
            continue
        opening = next((item for item in range(body, len(code)) if texts[item] in {'{', ';'}), None)
        if opening in closing:
            found.append((opening, closing[opening]))
    return found


def leaves_function(code):
    """True when a return, a process exit or a ? inside a block can end the function that owns these tokens."""
    closing, deferred = closing_brackets(code), deferred_bodies(code)
    blocks = [(start, end) for start, end in closing.items() if code[start].text == '{']
    for index, token in enumerate(code):
        if any(start <= index < end for start, end in deferred):
            continue
        exits = (token.text in {'exit', 'abort'} and index + 1 in closing and (index == 0 or code[index - 1].text != '.'))
        if token.text == 'return' or exits or (
                token.text == '?' and any(start < index < end for start, end in blocks)):
            return True
    return False


def built_from_registration(body):
    """Find whether run() always reaches one statement that registers the shared commands, builds the app and runs it."""
    if [token.text for token in body].count('register_commands') != 1:
        return False
    for statement in block_statements(body):
        if leaves_function(statement):
            return False
        if START_CHAIN.fullmatch(outline(statement)):
            closing = closing_brackets(statement)
            return any(contains([token.text for token in statement[index + 1:closing[index]]], 'generate_context', '!')
                       for index in closing if statement[index - 1].text == 'build')
    return False


def host_start_errors(source):
    """Require the product entry to run the app that carries the shared command registration."""
    code, scopes = functions(source)
    entries = [scope for scope in scopes if scope.name == 'run' and not scope.testing]
    contexts = [token for token in code if token.text == 'generate_context' and not any(
        scope.testing and scope.start < token.start < scope.end for scope in scopes
    )]
    if len(entries) != 1 or len(contexts) != 1 or not built_from_registration(entries[0].body):
        yield HOST_START_ERROR


def host_build_errors(source):
    texts = [token.text for token in tokens(source, normalize_raw_identifiers=True)]
    catalog = ('.', 'commands', '(', 'seamone_core', ':', ':', 'ipc', ':', ':', 'COMMAND_NAMES', ')')
    calls = sum(texts[index:index + 3] == ['.', 'commands', '('] for index in range(len(texts)))
    if calls != 1 or not contains(texts, *catalog):
        yield 'the build script must create command permissions from seamone_core::ipc::COMMAND_NAMES'


def host_checked_file_errors(path, description, check):
    if path.is_symlink() or not path.is_file():
        yield f'{path}: the checked host {description} must be a regular file'
        return
    for error in check(path.read_text(encoding='utf-8')):
        yield f'{path}: {error}'


def host_source_errors(root, targets):
    source_dir = root / 'src'
    if source_dir.is_symlink() or not source_dir.is_dir():
        yield f'{source_dir}: host source must be stored under src without symlinks'
        return
    adapter = root / HOST_IPC_ADAPTER
    yield from host_checked_file_errors(adapter, 'IPC adapter', host_adapter_errors)
    build_script = root / 'build.rs'
    yield from host_checked_file_errors(build_script, 'build script', host_build_errors)
    yield from host_checked_file_errors(source_dir / 'lib.rs', 'application entry', host_start_errors)
    if not any('custom-build' in target['kind'] for target in targets):
        yield f'{build_script}: Cargo must run the checked host build script'
    for target in targets:
        kind = set(target['kind'])
        path = Path(target['src_path'])
        if 'custom-build' in kind:
            if path != build_script:
                yield f'{path}: the host build script must be the regular build.rs file'
        elif not kind & {'test', 'bench', 'example'} and not path.resolve().is_relative_to(source_dir.resolve()):
            yield f'{path}: host product Rust targets must start under src'
    for path in sorted(source_dir.rglob('*')):
        if path.is_symlink():
            yield f'{path}: host source must be stored under src without symlinks'
        elif path != adapter and path.is_file() and path.suffix.lower() == '.rs':
            for error in host_ipc_errors(path.read_text(encoding='utf-8')):
                yield f'{path}: {error}'


def ui_source_errors(root, targets):
    source_dir = root.resolve() / 'src'
    manifest = root / 'Cargo.toml'
    if manifest.is_symlink():
        yield f'{manifest}: the checked UI Cargo.toml must be a regular file'
    dist = root / UI_DIST
    if dist.is_symlink():
        yield f'{dist}: Trunk output must stay in the checked UI directory'
    for target in targets:
        kind = set(target['kind'])
        path = Path(target['src_path'])
        if 'custom-build' in kind:
            yield f'{path}: UI cannot generate Rust source with a Cargo build script'
        elif not kind & {'test', 'bench', 'example'} and not path.resolve().is_relative_to(source_dir):
            yield f'{path}: UI product Rust targets must start under src'
    yield from trunk_config_errors(root)
    html = root / UI_INDEX
    if html.is_symlink() or not html.is_file():
        yield f'{html}: the checked Trunk entry must be a regular file'
    else:
        source = html.read_text(encoding='utf-8')
        for error in (*trunk_entry_errors(source), *ui_html_errors(source)):
            yield f'{html}: {error}'
    for path in sorted((root / 'src').rglob('*')):
        if path.is_symlink():
            yield f'{path}: UI source must be stored under src without symlinks'
        elif path.suffix == '.rs' and path.is_file():
            source = path.read_text(encoding='utf-8')
            for error in ui_output_errors(source):
                yield f'{path}: {error}'
            for error in ui_ipc_errors(path.relative_to(root), source):
                yield f'{path}: {error}'


def component_role(name):
    for role in COMPONENT_IMPORTS:
        prefix = f'seamone-{role}'
        if name == prefix or name.startswith(f'{prefix}-'):
            return role
    return None


def crate_role(name, manifest, workspace):
    manifest = Path(manifest)
    relative = manifest.relative_to(workspace) if manifest.is_relative_to(workspace) else None
    if relative is None or manifest.resolve() != workspace.resolve() / relative:
        return None, f'{manifest}: workspace manifests must use real paths inside the repository'

    if name in FL_ROUND_PATHS:
        expected = Path(FL_ROUND_PATHS[name]) / 'Cargo.toml'
        if relative != expected:
            return None, f'{manifest}: place {name} at {expected}'

    folder = relative.parts[0]
    role = component_role(name)
    if role is not None:
        if folder != role:
            return None, f'{manifest}: move {name} into the repository {role}/ directory'
        return role, None
    if folder in COMPONENT_IMPORTS:
        return None, f'{manifest}: use the seamone-{folder} package prefix under {folder}/'
    if name in WORKSPACE_IMPORTS:
        return name, None
    return None, f'{manifest}: classify workspace crate {name} in desktop/, phone/, client/, or server/'


def component_source_errors(root, role, targets):
    source_dirs = [root / name for name in ('src', 'tests', 'benches', 'examples')]
    paths = set()
    for target in targets:
        path = Path(target['src_path'])
        if 'custom-build' in target['kind']:
            if path != root / 'build.rs':
                yield f'{path}: {role}/ build scripts must use build.rs inside their package'
            else:
                paths.add(path)
        elif not any(path.is_relative_to(directory) for directory in source_dirs):
            yield f'{path}: {role}/ Rust targets must use source files inside their package'
    for directory in source_dirs:
        paths.add(directory)
        paths.update(directory.rglob('*'))
    for path in sorted(paths):
        if path.is_symlink():
            yield f'{path}: {role}/ source files and directories must not be symbolic links'
        elif path.is_file() and path.suffix.lower() == '.rs':
            source = path.read_text(encoding='utf-8')
            code = list(tokens(source, normalize_raw_identifiers=True))
            for index, token in enumerate(code):
                error = source_loading_error(code, index, role)
                if error is not None:
                    line = source.count('\n', 0, token.start) + 1
                    yield f'{path}: {line}: {error}'


def violations(packages, workspace):
    members = {package["name"]: Path(package["manifest_path"]).parent for package in packages}
    classification = {
        package["name"]: crate_role(package["name"], package["manifest_path"], workspace)
        for package in packages
    }
    if 'seamone-ui' not in members or 'seamone' not in members:
        yield f'{workspace}: Cargo must include the checked UI and Tauri host packages'
    else:
        yield from tauri_config_errors(workspace, members['seamone'], members['seamone-ui'])
    for package in packages:
        name = package["name"]
        manifest = package["manifest_path"]
        role, error = classification[name]
        if error is not None:
            yield error
            continue
        if role in COMPONENT_IMPORTS or name in FL_ROUND_PATHS:
            yield from component_source_errors(Path(manifest).parent, role, package['targets'])
        if name == "seamone-ui":
            aliases = {dep.get("rename") or dep["name"] for dep in package["dependencies"] if dep["name"] == "web-sys"}
            for feature, enabled in package.get("features", {}).items():
                for item in enabled:
                    owner, _, forwarded = item.partition('/')
                    if owner.rstrip('?') in aliases and forwarded in WEB_OUTPUT_FEATURES:
                        yield f"{manifest}: {feature}: UI web-sys output feature {forwarded} is forbidden; use runtime output"
            yield from ui_source_errors(Path(manifest).parent, package['targets'])
        elif name == "seamone":
            yield from host_source_errors(Path(manifest).parent, package['targets'])
        for feature, enabled in package.get("features", {}).items():
            if any(item == "test-support" or item.endswith("/test-support") for item in enabled):
                yield f"{manifest}: {feature}: test-support belongs only to the host's dev-dependency"
        for dep in package["dependencies"]:
            target = dep["name"]  # Cargo reports the package name separately from its import alias.
            kind = dep["kind"] or "normal"
            if name == "seamone-ui" and target == "web-sys":
                for feature in sorted(set(dep.get("features", [])) & WEB_OUTPUT_FEATURES):
                    yield f"{manifest}: UI web-sys output feature {feature} is forbidden; use runtime output"
            context = f"{manifest}: {name} -> {target} ({kind}, {dep['target'] or 'all targets'})"
            if "test-support" in dep.get("features", []) and not (
                name == "seamone" and target == "seamone-runtime" and kind == "dev"
            ):
                yield f"{context}: test-support belongs only to the host's dev-dependency"
            if name == "seamone" and kind == "normal" and not (
                target in HOST_NORMAL or target.startswith("tauri-plugin-")
            ):
                yield f"{context}: put native work in seamone-runtime and call seamone_runtime::LibraryService"
            if (name in FL_ROUND_PATHS or target in members or target in WORKSPACE_IMPORTS
                    or dep.get("path") or component_role(target)):
                if role in COMPONENT_IMPORTS:
                    target_role, _ = classification.get(target, (component_role(target), None))
                    allowed = WORKSPACE_IMPORTS.get(name, COMPONENT_IMPORTS[role])
                    if target_role not in allowed:
                        guidance = ', '.join(sorted(allowed))
                        yield f"{context}: {role}/ cannot import this package; use {guidance}"
                        continue
                elif target not in WORKSPACE_IMPORTS[name]:
                    yield f"{context}: use seamone_runtime::LibraryService in the host, or the shared domain in other crates"
                    continue
                if not dep.get("path") or Path(dep["path"]) != members.get(target):
                    yield f"{context}: depend on the workspace copy of {target}"
                continue
            if name == "seamone-core":
                if (target, kind) not in {("serde", "normal"), ("serde_json", "dev")}:
                    yield f"{context}: keep the domain free of adapters and build-time I/O"
                continue
            owner = ADAPTER_OWNERS.get(target)
            if name == "seamone-ui" and target == "hound":
                continue
            if target.startswith("objc2-"):
                owner = "seamone-runtime"
            if target.startswith("tauri-"):
                owner = "seamone"
            if owner and owner != name:
                yield f"{context}: import {target} in {owner}; use seamone_runtime::LibraryService for native work and IPC from the UI"


def main():
    result = subprocess.run(
        ["cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version=1"],
        check=True, stdout=subprocess.PIPE,
    )
    metadata = json.loads(result.stdout)
    members = set(metadata["workspace_members"])
    errors = list(violations(
        [p for p in metadata["packages"] if p["id"] in members], Path(metadata['workspace_root']),
    ))
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
