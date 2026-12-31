"""Confine verified segment writes and queue insertion to the authorized review gate."""

import json
import re
import sqlite3
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass
from functools import lru_cache
from itertools import product
from pathlib import Path

from check_lint_exceptions import git
from rust_tokens import module_path_attribute, tokens

ROOT = Path(__file__).resolve().parent.parent
RUNTIME = 'crates/seamone-runtime/src'
STORE = f'{RUNTIME}/store.rs'
GATE_MODULE = f'{RUNTIME}/write_guard.rs'
GATE = 'WritePermit'
DEFINITIONS = {sqlite3.SQLITE_CREATE_TRIGGER, sqlite3.SQLITE_CREATE_TEMP_TRIGGER,
               sqlite3.SQLITE_CREATE_VIEW, sqlite3.SQLITE_CREATE_TEMP_VIEW}
BLOCK_KEYWORDS = r'if|for|while|loop|match|unsafe|\{|(?:pub (?:\( \) )?)?(?:async |const |unsafe )*fn|impl|mod|struct|enum|trait'
BLOCK_CONTINUATIONS = {'else', '.', '?', '=', 'in', '|', '&'}
SQLITE_LARGEST_INTEGER = 2**63 - 1
SAMPLE_REVISIONS = ((1, 2), (2, 1), (SQLITE_LARGEST_INTEGER, SQLITE_LARGEST_INTEGER - 1))
SQL_METHODS = {'execute', 'execute_batch', 'prepare', 'prepare_cached', 'prepare_with_flags', 'prepare_cached_with_flags', 'query_row', 'query_one', 'query_row_and_then'}


@dataclass
class Function:
    name: str
    start: int
    end: int
    header: list
    body: list
    testing: bool = False
    attributes: tuple = ()


def item_attributes(code, index):
    cursor = index - 1
    while cursor >= 0:
        if code[cursor].text in {'pub', 'async', 'unsafe', 'const', 'extern', 'default'}:
            cursor -= 1
        elif code[cursor].text == ')':
            start, depth = cursor - 1, 1
            while start >= 0 and depth:
                depth += (code[start].text == ')') - (code[start].text == '(')
                start -= 1
            if start < 0 or code[start].text != 'pub':
                break
            cursor = start - 1
        else:
            break
    found = []
    while cursor >= 0 and code[cursor].text == ']':
        end, depth = cursor, 1
        cursor -= 1
        while cursor >= 0 and depth:
            depth += (code[cursor].text == ']') - (code[cursor].text == '[')
            cursor -= 1
        if cursor < 0 or code[cursor].text != '#':
            break
        found.append(' '.join(token.text for token in code[cursor:end + 1]))
        cursor -= 1
    return found


def test_attribute(attributes):
    return '# [ cfg ( test ) ]' in attributes or '# [ test ]' in attributes


def runtime_sources(root):
    names = git(root, 'ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', RUNTIME).split('\0')
    return sorted(name for name in set(filter(None, names))
                  if name.endswith('.rs') and (root / name).is_file())


def module_files(root, gated):
    """List runtime module files whose own or enclosing mod declaration passes the gate."""
    found, seen = set(), set()
    def visit(path, inherited=False):
        if path in seen or not path.is_file():
            return
        seen.add(path)
        if inherited:
            found.add(path.relative_to(root).as_posix())
        code, _ = functions(path.read_text(encoding='utf-8'))
        directory = path.parent if path.name in {'lib.rs', 'mod.rs'} else path.parent / path.stem
        for index in range(len(code) - 2):
            if code[index].text != 'mod' or code[index + 2].text != ';':
                continue
            name = code[index + 1].text
            direct, nested = directory / (name + '.rs'), directory / name / 'mod.rs'
            child = direct if direct.is_file() else nested
            visit(child, inherited or gated(item_attributes(code, index)))
    visit(root / RUNTIME / 'lib.rs')
    return found


def test_files(root):
    return module_files(root, test_attribute)


@lru_cache(maxsize=None)
def functions(source, test_only=False):
    code = list(tokens(source, normalize_raw_identifiers=True))
    closing, stack = {}, []
    for index, token in enumerate(code):
        if token.text == '{':
            stack.append(index)
        elif token.text == '}':
            if not stack:
                raise ValueError('unbalanced Rust braces')
            closing[stack.pop()] = index
    if stack:
        raise ValueError('unbalanced Rust braces')
    containers, found = [], []
    for index, token in enumerate(code):
        if token.text not in {'impl', 'mod', 'fn'} or index + 1 >= len(code):
            continue
        if source.startswith('r#', token.start):
            continue
        if token.text == 'fn' and not re.fullmatch(r'[A-Za-z_]\w*', code[index + 1].text):
            continue
        end = index + 1
        while end < len(code) and code[end].text not in {'{', ';'}:
            end += 1
        if end >= len(code) or code[end].text != '{':
            continue
        stop = closing[end]
        if token.text == 'impl':
            label = ' '.join(item.text for item in code[index + 1:end])
        else:
            label = code[index + 1].text
        parents = [container for container in containers if container[0] < index < container[1]]
        attributes = (*item_attributes(code, index), *(item for parent in parents for item in parent[3]))
        testing = test_only or test_attribute(attributes)
        name = '::'.join([*(parent[2] for parent in parents), label])
        if token.text == 'fn':
            found.append(Function(name, code[index].start, code[stop].end,
                                  code[index:end], code[end + 1:stop], testing, attributes))
        containers.append((end, stop, label, attributes))
    return code, found


def innermost(scopes, token):
    enclosing = [scope for scope in scopes if scope.start <= token.start < scope.end]
    return min(enclosing, key=lambda scope: scope.end - scope.start) if enclosing else None


def closing_brackets(code):
    """Pair each opening bracket index with its closing index."""
    pairs, stack = {}, []
    for index, token in enumerate(code):
        if token.text in {'(', '[', '{'}:
            stack.append(index)
        elif token.text in {')', ']', '}'} and stack:
            pairs[stack.pop()] = index
    return pairs


def split_outside_brackets(code, *separator):
    """Split tokens at every separator that no bracket encloses."""
    closing, parts, start, index = closing_brackets(code), [], 0, 0
    while index < len(code):
        if tuple(token.text for token in code[index:index + len(separator)]) == separator:
            parts.append(code[start:index])
            start = index = index + len(separator)
        else:
            index = closing.get(index, index) + 1
    return [*parts, code[start:]]


def outline(code):
    """Join a statement's own tokens, leaving out what its brackets enclose."""
    closing, texts, index = closing_brackets(code), [], 0
    while index < len(code):
        texts.append(code[index].text)
        if index in closing:
            index = closing[index]
            texts.append(code[index].text)
        index += 1
    return ' '.join(texts)


def block_statements(code):
    """Split a block body into its direct statements, each kept with the attributes that gate it."""
    closing, found, start, index = closing_brackets(code), [], 0, 0
    while index < len(code):
        index = closing.get(index, index)
        ended = code[index].text == ';'
        if code[index].text == '}':
            following = code[index + 1].text if index + 1 < len(code) else None
            ended = following not in BLOCK_CONTINUATIONS and re.match(
                r"(?:# \[ \] )*(?:' \w+ : )?(?:" + BLOCK_KEYWORDS + r')(?: |$)', outline(code[start:index + 1])) is not None
        index += 1
        if ended:
            found.append(code[start:index])
            start = index
    return [*found, code[start:]] if start < len(code) else found


def statements_before(code, token):
    """List the statements that must finish before control reaches token."""
    for statement in block_statements(code):
        if statement[-1].end <= token.start:
            yield statement
            continue
        for opening, end in sorted(closing_brackets(statement).items()):
            if statement[opening].text == '{' and statement[opening].start < token.start < statement[end].start:
                yield from statements_before(statement[opening + 1:end], token)
                break
        return


def test_regions(code):
    """Body ranges of test-only inline modules."""
    regions = []
    for index, token in enumerate(code):
        if token.text != 'mod' or not test_attribute(item_attributes(code, index)):
            continue
        end = index + 2
        if end < len(code) and code[end].text == '{':
            depth = 1
            end += 1
            while end < len(code) and depth:
                depth += (code[end].text == '{') - (code[end].text == '}')
                end += 1
            regions.append((token.start, code[end - 1].end))
    return regions


def string_value(token):
    value = token.text
    raw = re.fullmatch(r'r(#+)?"(.*)"\1', value, re.S)
    if raw:
        return raw[2]
    if value.startswith('r"') and value.endswith('"'):
        return value[2:-1]
    if not value.startswith('"'):
        return None
    result, index = [], 1
    escapes = {'n': '\n', 'r': '\r', 't': '\t', '0': '\0', '\\': '\\', '"': '"', "'": "'"}
    while index < len(value) - 1:
        character = value[index]
        index += 1
        if character != '\\':
            result.append(character)
            continue
        escape = value[index]
        index += 1
        if escape in escapes:
            result.append(escapes[escape])
        elif escape == 'x':
            result.append(chr(int(value[index:index + 2], 16)))
            index += 2
        elif escape == 'u' and value[index:index + 1] == '{':
            end = value.index('}', index)
            result.append(chr(int(value[index + 1:end].replace('_', ''), 16)))
            index = end + 1
        elif escape in '\r\n':
            while index < len(value) - 1 and value[index].isspace():
                index += 1
        else:
            raise ValueError(f'unsupported Rust escape: \\{escape}')
    return ''.join(result)


def sql_literal(token):
    value = token.text
    start = value.find('"')
    if start < 0 or not (value.startswith('"') or value.startswith('r')):
        return False
    rough = value[start + 1:]
    rough = re.sub(r'\A(?:\s|\\[nrt]|--[^\n]*(?:\n|$)|/\*.*?\*/)*', '', rough, flags=re.S)
    return bool(re.match(r'(?:SELECT|INSERT|REPLACE|UPDATE|DELETE|WITH|CREATE|ALTER|DROP|PRAGMA)\b', rough, re.I))


def migration_include(code, index, path, owner):
    """Name the adjacent schema file that Store::open includes at this token."""
    if (path != STORE or owner != 'Store::open'
            or [token.text for token in code[index:index + 3]] != ['include_str', '!', '(']
            or index + 3 >= len(code)):
        return None
    name = string_value(code[index + 3])
    return name if name is not None and re.fullmatch(r'[\w-]+\.sql', name) else None


def migrations(root):
    """Read schema files in the order Store::open applies them."""
    _, scopes = functions((root / STORE).read_text(encoding='utf-8'))
    found = []
    for scope in scopes:
        if scope.name == 'Store::open' and not scope.testing:
            found.extend(filter(None, (migration_include(scope.body, index, STORE, scope.name)
                                       for index in range(len(scope.body)))))
    if not found:
        raise ValueError(f'{STORE}: Store::open applies no schema migration')
    return found


def statements(sql):
    partial = ''
    for char in sql:
        partial += char
        if char == ';' and sqlite3.complete_statement(partial):
            yield partial
            partial = ''
    if partial.strip():
        yield partial


def protected_write(action, table, column):
    table, column = (table or '').lower(), (column or '').lower()
    if action == sqlite3.SQLITE_INSERT and table in {'segments', 'training_queue'}:
        return table
    if action == sqlite3.SQLITE_UPDATE and (
        (table == 'segments' and column == 'body')
        or (table == 'training_queue' and column in {'segment_id', 'revision', 'recording_revision'})
    ):
        return table
    return None


def tables(db):
    return {name.lower() for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}


def migrate(db, name, sql, replaced):
    """Apply one schema, allowing queue rows only when copied from the queue it replaces."""
    for statement in statements(sql):
        written, read = set(), set()

        def authorize(action, table, column, _database, _trigger):
            if action in DEFINITIONS:
                return sqlite3.SQLITE_DENY
            if action == sqlite3.SQLITE_READ:
                read.add((table or '').lower())
            target = protected_write(action, table, column)
            if target:
                written.add(target)
            return sqlite3.SQLITE_OK

        before = tables(db)
        failure = None
        db.set_authorizer(authorize)
        try:
            db.execute(statement)
        except sqlite3.Error as error:
            failure = error
        finally:
            db.set_authorizer(None)
        if 'segments' in written:
            raise ValueError(f'{name}: migration writes segments without playback evidence')
        if 'training_queue' in written and not (read and read <= replaced):
            raise ValueError(f'{name}: migration adds training_queue rows that were not copied from the replaced queue')
        if failure is not None:
            raise ValueError(f'{name}: migration cannot be applied: {failure}') from failure
        after = tables(db)
        if 'training_queue' in before - after:
            replaced |= after - before


def json_value(document, path):
    """Read one JSON path the way SQLite's json_extract does."""
    if document is None:
        return None
    value = json.loads(document)
    for name, position in re.findall(r'\.(\w+)|\[(\d+)\]', path):
        try:
            value = value[name] if name else value[int(position)]
        except (KeyError, IndexError, TypeError):
            return None
    return json.dumps(value) if isinstance(value, (dict, list)) else value


def store_sample_library(db):
    """Fill the first schema with queued and never queued segments at both ends of the revision range."""
    samples = product(SAMPLE_REVISIONS, ('pending', 'running', 'stale', 'complete', None))
    for number, ((revision, recording_revision), status) in enumerate(samples, 1):
        recording, segment = f'recording-{number}', f'segment-{number}'
        info = {'id': recording, 'name': recording, 'samples': 16_000, 'revision': recording_revision,
                'engine': 'whisper', 'model': 'small'}
        body = {'id': segment, 'recording_id': recording, 'recording_revision': recording_revision,
                'revision': revision, 'range': {'start': 0, 'end': 16_000}, 'machine_text': 'text', 'text': 'text',
                'verdict': 'yes', 'needs_correction': False,
                'verified': {'revision': revision, 'text': 'text', 'source': 'accepted'}}
        db.execute('INSERT INTO recordings(id,revision,samples,sha256,info) VALUES (?,?,16000,?,?)',
                   (recording, recording_revision, recording, json.dumps(info)))
        db.execute('INSERT INTO segments(id,recording_id,revision,body) VALUES (?,?,?,?)',
                   (segment, recording, revision, json.dumps(body)))
        if status is not None:
            db.execute('INSERT INTO training_queue(segment_id,revision,recording_revision,status,adapter_id) VALUES (?,?,?,?,?)',
                       (segment, revision, recording_revision, status, 'adapter' if status == 'complete' else None))


def queued_revisions(db, name):
    try:
        return Counter(db.execute('SELECT segment_id,revision,recording_revision FROM training_queue'))
    except sqlite3.Error as error:
        raise ValueError(f'{name}: migration must keep training_queue readable: {error}') from error


def database(root=ROOT):
    db = sqlite3.connect(':memory:', cached_statements=0, isolation_level=None)
    # Older SQLite builds lack these functions. Override built-ins too so every host inspects with the same results.
    db.create_function('unixepoch', -1, lambda *_: 0)
    db.create_function('json_extract', -1, json_value)
    replaced, queue = set(), None
    try:
        for name in migrations(root):
            path = root / RUNTIME / name
            if path.is_symlink():
                raise ValueError(f'{name}: migration must be a regular file beside store.rs')
            migrate(db, name, path.read_text(encoding='utf-8'), replaced)
            if queue is None:
                store_sample_library(db)
                queue = queued_revisions(db, name)
            elif queued_revisions(db, name) != queue:
                raise ValueError(f'{name}: migration must keep every training_queue row with its segment and revisions, and add none')
    except (OSError, ValueError, sqlite3.Error):
        db.close()
        raise
    return db


def writes(db, sql):
    found = set()

    def authorize(action, table, column, _database, _trigger):
        if action in DEFINITIONS:
            found.add('trigger/view definition')
        target = protected_write(action, table, column)
        if target:
            found.add(target)
        return sqlite3.SQLITE_OK

    db.set_authorizer(authorize)
    try:
        for statement in statements(sql):
            statement = re.sub(r'\A(?:\s|;|--[^\n]*(?:\n|$)|/\*.*?\*/)*', '', statement, flags=re.S)
            if not statement:
                continue
            try:
                db.execute('EXPLAIN ' + statement)
            except sqlite3.ProgrammingError as error:
                # Authorization runs during preparation, before parameter binding.
                if 'binding' not in str(error).lower():
                    raise
            except sqlite3.OperationalError as error:
                # EXPLAIN never creates fixture triggers, so their later teardown has no live target.
                if not (re.match(r'\s*DROP\s+TRIGGER\b', statement, re.I) and 'no such trigger:' in str(error)):
                    raise
    finally:
        db.set_authorizer(None)
    return found


def contains(texts, *sequence):
    return any(tuple(texts[index:index + len(sequence)]) == sequence for index in range(len(texts)))


def refused_condition(statement):
    """Read the condition under which an if always leaves the function with an error."""
    last = len(statement) - 1
    opening = next((start for start, end in closing_brackets(statement).items() if end == last), last)
    body = block_statements(statement[opening + 1:last])
    if statement[0].text != 'if' or not body or not re.fullmatch(r'return Err \( \)(?: ;)?', outline(body[-1])):
        return []
    return statement[1:opening]


def argument_of_type(header, kind):
    """Name the function argument declared with this type."""
    texts = [item.text for item in header]
    if kind not in texts:
        return None
    index = texts.index(kind)
    while texts[index - 2:index] == [':', ':']:
        index -= 3
    return texts[index - 2] if texts[index - 1] == ':' else None


def transcript_name(code):
    """Name the variable an expression borrows or copies, or nothing for any other expression."""
    named = re.fullmatch(r'(?:[&*] )*(\w+)(?: \. (?:clone|to_owned) \( \))*', ' '.join(token.text for token in code))
    return named[1] if named else None


def saved_transcripts(statements):
    """Name the transcript serialized for storage and every value refused unless equal to it."""
    saved, equal = set(), []
    for statement in statements:
        texts, closing = [token.text for token in statement], closing_brackets(statement)
        saved.update(transcript_name(statement[index + 2:closing[index + 1]]) for index, text in enumerate(texts)
                     if text == 'to_string' and index + 1 in closing)
        for refused in split_outside_brackets(refused_condition(statement), '|', '|'):
            compared = split_outside_brackets(refused, '!', '=')
            if len(compared) == 2:
                equal.append({transcript_name(side) for side in compared})
    saved.discard(None)
    for _ in equal:
        saved.update(*(pair for pair in equal if None not in pair and pair & saved))
    return saved


def assignments(statements):
    """Pair the pattern each let or plain assignment sets with its value."""
    for statement in statements:
        if re.match(r'(?:# \[ \] )*(?:let [^=]*|\w+ )= ', outline(statement)):
            target, *values = split_outside_brackets(statement, '=')
            yield ([token.text for token in split_outside_brackets(target, ':')[0]],
                   ' '.join(token.text for part in values for token in part))


def next_transcripts(statements, saved):
    """Name every value that holds the saved transcript or a new review transition."""
    found = set(saved)
    for pattern, value in assignments(statements):
        held = any(re.search(rf'\b{name}\b(?! \. (?!clone\b|to_owned\b))', value) for name in found)
        if held or re.search(r'\. apply \(', value):
            found.update(text for text in pattern if re.fullmatch(r'[a-z_]\w*', text))
    return found


def bound_once(name, header, statements):
    """True when a name keeps the value of its only, immutable binding."""
    signature = ' '.join(token.text for token in header)
    patterns = [pattern for pattern, _ in assignments(statements) if name in pattern]
    parameter = re.search(rf'\b{name} : (?!:)', signature) is not None
    mutable = (any('mut' in pattern for pattern in patterns)
               or re.search(rf"\bmut {name} : |\b{name} : & (?:' \w+ )?mut ", signature) is not None)
    return len(patterns) + parameter <= 1 and not mutable


def admits_review(statement, review, header, before):
    """True when a review that refuses to turn the stored transcript into the saved one always leaves the function."""
    call = rf'{review} \. admit \( \)'
    refused = refused_condition(statement)
    if re.fullmatch(rf'let Err \( \) = {call}|{call} \. is_err \( \)', outline(refused)):
        code = refused
    elif re.fullmatch(rf'{call}(?: \. map_err \( \))? \? ;', outline(statement)):
        code = statement
    else:
        return False
    opening = [token.text for token in code].index('admit') + 1
    arguments = split_outside_brackets(code[opening + 1:closing_brackets(code)[opening]], ',')
    names = [transcript_name(argument) for argument in arguments if argument]
    saved = saved_transcripts(before)
    return (len(names) == 2 and all(name is not None and bound_once(name, header, before) for name in names)
            and names[0] not in next_transcripts(before, saved) and names[1] in saved)


def excludes_verified(statement, header):
    """True when verified text is cleared here or always leaves the function with an error."""
    if re.fullmatch(r'\w+ \. verified = None ;', outline(statement)):
        return True
    checked = re.fullmatch(
        r'(?:.* \| \| )?(?:(\w+) \. iter \( \) \. any \( \| (\w+) \| \2 \. verified \. is_some \( \) \)'
        r'|\w+ \. verified \. is_some \( \))', ' '.join(item.text for item in refused_condition(statement)))
    return checked is not None and (checked[1] is None or checked[1] in [item.text for item in header])


def permit_error(scope, token, critical):
    """Explain why a protected write inside the persistence module lacks authority, if it does."""
    if scope is None or not re.match(rf'{GATE}\b[^:]*::\w+$', scope.name):
        return 'outside the authorized review gate'
    before = list(statements_before(scope.body, token))
    review = argument_of_type(scope.header, 'AuthorizedReview')
    if review is not None and any(admits_review(statement, review, scope.header, before) for statement in before):
        return None
    if 'training_queue' in critical:
        return 'before admitting an AuthorizedReview that compares the stored transcript with the saved one'
    if any(excludes_verified(statement, scope.header) for statement in before):
        return None
    return 'without admitting an AuthorizedReview or excluding verified text'


def prepared_calls(code):
    """Track local prepare* bindings and their lexical block, including let shadowing."""
    closing = closing_brackets(code)
    bindings, calls, data = [], set(), []
    for index, token in enumerate(code):
        if token.text == 'let':
            name = index + 1
            if name < len(code) and code[name].text == 'mut':
                name += 1
            if name + 1 < len(code) and code[name + 1].text == '=':
                end = name + 2
                while end < len(code) and code[end].text != ';':
                    end += 1
                stop = min((finish for start, finish in closing.items()
                            if code[start].text == '{' and start < index < finish), default=len(code))
                prepared = any(code[cursor].text in SQL_METHODS and code[cursor].text.startswith('prepare')
                               and cursor > name + 2 and code[cursor - 1].text in {'.', ':'}
                               and cursor + 1 < end and code[cursor + 1].text == '('
                               for cursor in range(name + 2, end))
                bindings.append((code[name].text, index, stop, prepared))
        if (token.text in {'execute', 'query_row'} and index >= 2
                and code[index - 1].text == '.' and index + 1 < len(code)
                and code[index + 1].text == '('):
            receiver = code[index - 2].text
            if index >= 3 and code[index - 3].text in {'.', ':'}:
                continue
            binding = next((item for item in reversed(bindings)
                            if item[0] == receiver and item[1] < index < item[2]), None)
            if binding is not None and binding[3]:
                calls.add(index)
                data.append((index + 1, closing.get(index + 1, index + 1)))
    return calls, data


def violations(source, path, db, test_only=False):
    code, scopes = functions(source, test_only)
    testing = test_regions(code)
    connections = {'Connection'}
    for index, token in enumerate(code[:-2]):
        if token.text in connections and code[index + 1].text == 'as':
            connections.add(code[index + 2].text)
    changed = True
    while changed:
        previous = connections.copy()
        for index, token in enumerate(code[:-3]):
            if token.text == 'type' and code[index + 2].text == '=':
                end = index + 3
                while end < len(code) and code[end].text != ';':
                    end += 1
                if any(item.text in connections for item in code[index + 3:end]):
                    connections.add(code[index + 1].text)
        changed = connections != previous
    diagnostics = []
    decoded_arguments = {}
    prepared, bound_data = prepared_calls(code)

    def reject(token, reason):
        line = source.count('\n', 0, token.start) + 1
        diagnostics.append(f'{path}:{line}: {reason}; use {GATE} for verified writes and training_queue insertion')

    for index, token in enumerate(code):
        scope = innermost(scopes, token)
        name = scope.name if scope else '<outside function>'
        if test_only or (scope is not None and scope.testing) or any(start <= token.start < stop for start, stop in testing):
            continue
        receiver = index - 3
        connection_type = receiver >= 0 and code[receiver].text in connections
        if receiver >= 0 and code[receiver].text == '>':
            start, depth = receiver - 1, 1
            while start >= 0 and depth:
                depth += (code[start].text == '>') - (code[start].text == '<')
                start -= 1
            connection_type = any(item.text in connections for item in code[start + 1:receiver])
        is_open = (token.text.startswith('open') and index >= 3
                   and [item.text for item in code[index - 2:index]] == [':', ':']
                   and connection_type)
        authority_owner = path == GATE_MODULE or (path == STORE and name == 'Store::open')
        if token.text in {'Batch', 'raw_execute', 'raw_bind_parameter'}:
            reject(token, f'{name} cannot use raw SQL API {token.text}')
        if token.text in {'authorizer', 'hooks'} and not authority_owner:
            reject(token, f'{name} cannot change SQLite authorization outside Store::open and write_guard')
        if is_open and (path != STORE or name != 'Store::open'):
            reject(token, f'{name} cannot open a SQLite connection outside Store::open')
        if token.text == 'path' and index + 1 < len(code) and code[index + 1].text == '=' and module_path_attribute(code, index):
            target = index + 1
            while target < len(code) and code[target].text not in {'mod', 'fn', 'struct', 'enum', 'impl'}:
                target += 1
            if not test_attribute(item_attributes(code, target)):
                reject(token, f'{name} cannot use #[path] outside test-only code')
        if token.text in {'stringify', 'include_str'} and index + 1 < len(code) and code[index + 1].text == '!':
            if migration_include(code, index, path, name) is None:
                reject(token, f'{name} cannot use {token.text}! outside the schema migrations in Store::open')
        if token.text == '.' and index + 1 < len(code) and code[index + 1].text == '$':
            reject(token, f'{name} cannot dispatch a method through a macro variable')
        if (token.text in SQL_METHODS and index > 0 and code[index - 1].text in {'.', ':'}
                and index + 1 < len(code) and code[index + 1].text != '('):
            reject(token, f'{name} cannot use a SQL method reference')
        if index in prepared:
            continue

        if (token.text in SQL_METHODS and index > 0 and code[index - 1].text in {'.', ':'}
                and index + 2 < len(code) and code[index + 1].text == '('):
            argument_index = index + 2
            if code[index - 1].text == ':':
                depth = 0
                while argument_index < len(code):
                    text = code[argument_index].text
                    if depth == 0 and text == ',':
                        argument_index += 1
                        break
                    depth += text in {'(', '[', '{'}
                    depth -= text in {')', ']', '}'}
                    argument_index += 1
            if argument_index >= len(code):
                reject(token, f'{name} has an unreadable SQL argument')
                continue
            argument = code[argument_index]
            migration = migration_include(code, index + 2, path, name) is not None
            try:
                argument_sql = string_value(argument)
            except (ValueError, IndexError) as error:
                reject(argument, f'{name} has an invalid Rust SQL literal: {error}')
                continue
            if argument_sql is None and not migration:
                reject(token, f'{name} uses dynamic SQL that cannot establish a verified-write boundary')
            elif argument_sql is not None:
                decoded_arguments[argument.start] = argument_sql
        if token.start not in decoded_arguments and (any(start < index < stop for start, stop in bound_data) or not sql_literal(token)):
            continue
        try:
            sql = decoded_arguments.get(token.start) if token.start in decoded_arguments else string_value(token)
        except (ValueError, IndexError) as error:
            reject(token, f'{name} has an invalid Rust SQL literal: {error}')
            continue
        if sql is None:
            continue
        try:
            critical = writes(db, sql)
        except sqlite3.Error as error:
            reject(token, f'{name} has SQL that cannot be inspected: {error}')
            continue
        if not critical:
            continue
        if 'trigger/view definition' in critical:
            reject(token, f'{name} defines a trigger or view that can hide verified writes')
            continue
        reason = permit_error(scope, token, critical) if path == GATE_MODULE else 'outside the authorized review gate'
        if reason:
            reject(token, f'{name} writes {", ".join(sorted(critical))} {reason}')
    return diagnostics


def check(root):
    diagnostics = []
    db = database(root)
    try:
        tests = test_files(root)
        for name in runtime_sources(root):
            source = (root / name).read_text(encoding='utf-8')
            diagnostics.extend(violations(source, name, db, name in tests))
    finally:
        db.close()
    return diagnostics


def main():
    try:
        diagnostics = check(ROOT)
    except (OSError, ValueError, sqlite3.Error, subprocess.CalledProcessError) as error:
        diagnostics = [f'cannot inspect review writes: {error}; use {GATE}']
    for diagnostic in diagnostics:
        print(diagnostic, file=sys.stderr)
    return int(bool(diagnostics))


if __name__ == '__main__':
    sys.exit(main())
