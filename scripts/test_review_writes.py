"""Check SQL writes even when labels are deserialized rather than constructed."""

import re
import shutil
import sqlite3
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import check_review_writes
from check_review_writes import GATE_MODULE, ROOT, RUNTIME, STORE, check, database, violations

PATH = STORE


class SQLiteWithoutOptionalFunctions(sqlite3.Connection):
    """Simulate preparation on a build missing SQL functions until a user function is registered."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.registered = set()

    def create_function(self, name, *args, **kwargs):
        super().create_function(name, *args, **kwargs)
        self.registered.add(name)

    def check_functions(self, sql):
        for name in ('unixepoch', 'json_extract'):
            if re.search(r'\b' + name + r'\s*\(', sql, re.I) and name not in self.registered:
                raise sqlite3.OperationalError('no such function: ' + name)

    def execute(self, sql, *args, **kwargs):
        self.check_functions(sql)
        return super().execute(sql, *args, **kwargs)

    def executescript(self, sql):
        self.check_functions(sql)
        return super().executescript(sql)


class ReviewWrites(unittest.TestCase):
    def setUp(self):
        self.db = database()
        self.addCleanup(self.db.close)

    def errors(self, source, path=PATH):
        return '\n'.join(violations(source, path, self.db))

    def product_copy(self):
        scratch = ROOT / '.tmp/review-write-tests'
        scratch.mkdir(parents=True, exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        shutil.copytree(ROOT / RUNTIME, root / RUNTIME)
        subprocess.run(['git', 'init', '-q'], cwd=root, check=True)
        return root

    def add_migration(self, root, sql):
        store = root / STORE
        source = store.read_text(encoding='utf-8')
        last = 'tx.execute_batch(include_str!("schema-v4.sql"))'
        self.assertIn(last, source)
        store.write_text(source.replace(last, last + '.map_err(|e| e.to_string())?; tx.execute_batch(include_str!("schema-next.sql"))'),
                         encoding='utf-8')
        (root / RUNTIME / 'schema-next.sql').write_text(sql, encoding='utf-8')

    def test_inspection_is_identical_with_and_without_optional_sqlite_functions(self):
        connect = sqlite3.connect
        with connect(':memory:', factory=SQLiteWithoutOptionalFunctions) as unsupported:
            for sql in ('EXPLAIN SELECT unixepoch()', 'EXPLAIN SELECT json_extract(?, ?)'):
                with self.subTest(sql=sql), self.assertRaisesRegex(sqlite3.OperationalError, 'no such function'):
                    unsupported.execute(sql)
        unsupported.close()
        source = (ROOT / PATH).read_text(encoding='utf-8')
        native = violations(source, PATH, self.db)
        self.assertEqual(native, [])
        with patch.object(check_review_writes.sqlite3, 'connect',
                          side_effect=lambda *args, **kwargs: connect(*args, factory=SQLiteWithoutOptionalFunctions, **kwargs)):
            older = database()
        self.addCleanup(older.close)
        self.assertEqual(violations(source, PATH, older), native)
        forbidden = '''fn bypass() {
            db.execute("UPDATE segments SET body=json_extract(?1,'$.body') WHERE revision<=unixepoch()", params);
            db.execute("INSERT INTO training_queue(segment_id,revision) VALUES (?1,unixepoch())", params);
        }'''
        for db in (self.db, older):
            diagnostic = violations(forbidden, PATH, db)
            self.assertEqual(len(diagnostic), 2)
            self.assertTrue(all('outside the authorized review gate' in error for error in diagnostic))

    def test_inspection_functions_override_existing_host_implementations(self):
        connect = sqlite3.connect
        def host_connection(*args, **kwargs):
            db = connect(*args, **kwargs)
            db.create_function('unixepoch', -1, lambda *_: 123)
            db.create_function('json_extract', -1, lambda *_: 'host-specific')
            return db
        with patch.object(check_review_writes.sqlite3, 'connect', side_effect=host_connection):
            db = database()
        self.addCleanup(db.close)
        self.assertEqual(db.execute("SELECT unixepoch(), json_extract('{}','$.a')").fetchone(), (0, None))

    def test_direct_body_write_and_queue_insertion_are_rejected(self):
        source = '''impl Store { pub fn confirm_all(&mut self) {
            let label: VerifiedText = serde_json::from_str(body).unwrap();
            self.db.execute("UPDATE segments SET body=?1 WHERE id=?2", params);
            self.db.execute("INSERT INTO training_queue(segment_id,revision) VALUES (?1,?2)", params);
        }}'''
        diagnostic = self.errors(source)
        self.assertIn('Store::confirm_all writes segments', diagnostic)
        self.assertIn('Store::confirm_all writes training_queue', diagnostic)
        self.assertIn('WritePermit', diagnostic)

    def test_raw_identifiers_keep_the_actual_review_scope_name(self):
        source = 'impl Store { fn r#confirm_all(&self) { self.db.r#execute("UPDATE segments SET body=?1 WHERE id=?2", params); } }'
        self.assertIn('Store::confirm_all writes segments outside the authorized review gate', self.errors(source))
        ordinary = 'fn r#read(&self) { let r#fn = 1; self.db.r#query_row("SELECT body FROM segments WHERE id=?1", params, callback); }'
        self.assertEqual(self.errors(ordinary), '')

    def test_raw_keyword_function_names_do_not_introduce_fake_parent_scopes(self):
        for keyword in ('mod', 'impl', 'fn'):
            with self.subTest(keyword=keyword):
                source = 'impl Store { fn r#' + keyword + '(&self) { fn read() {} read(); } }'
                names = [scope.name for scope in check_review_writes.functions(source)[1]]
                self.assertEqual(names, ['Store::' + keyword, 'Store::' + keyword + '::read'])

    def test_repository_writes_match_the_boundary(self):
        self.assertEqual(check(ROOT), [])

    def test_protected_sql_belongs_to_the_private_permit(self):
        body = '''fn review(authorization: AuthorizedReview<'_>, next: &Segment) {
            authorization.admit(previous, next)?;
            let body = serde_json::to_string(next)?;
            db.execute("UPDATE segments SET body=?1 WHERE id=?2", params);
            db.execute("INSERT INTO training_queue(segment_id,revision) VALUES (?1,?2)", params);
        }'''
        self.assertEqual(self.errors("impl WritePermit<'_> { " + body + ' }', GATE_MODULE), '')
        for source, path in (
            ("impl WritePermit<'_> { " + body + ' }', PATH),
            ('impl WriteAccess { ' + body + ' }', GATE_MODULE),
            ('impl Writer for WritePermit { ' + body + ' }', GATE_MODULE),
            (body, GATE_MODULE),
        ):
            with self.subTest(source=source, path=path):
                diagnostic = self.errors(source, path)
                self.assertIn('writes segments outside the authorized review gate', diagnostic)
                self.assertIn('writes training_queue outside the authorized review gate', diagnostic)

    def test_the_permit_cannot_save_a_label_without_playback_evidence(self):
        root = self.product_copy()
        path = root / GATE_MODULE
        original = path.read_text(encoding='utf-8')
        self.assertEqual(check(root), [])
        admitted = 'authorization.admit(&current, &expected)?;'
        cleared = 'segment.verified = None;'
        refused = 'if segments.iter().any(|segment| segment.verified.is_some())'
        unproven = 'before admitting an AuthorizedReview'
        unverified = 'without admitting an AuthorizedReview or excluding verified text'
        for text, replacement, reason in (
            (admitted, '', unproven),
            (admitted, 'let _ = authorization.admit(&current, &expected);', unproven),
            (admitted, 'authorization.admit(&current, &expected).ok();', unproven),
            (admitted, 'authorization.admit(&current, &expected).or(Ok::<(), String>(()))?;', unproven),
            (admitted, '#[cfg(test)]\n        ' + admitted, unproven),
            (admitted, 'if cfg!(test) { ' + admitted + ' }', unproven),
            (admitted, 'let admit = || { ' + admitted + ' Ok(()) };', unproven),
            (admitted, 'other.admit(&current, &expected)?;', unproven),
            (admitted, 'if let Err(error) = authorization.admit(&current, &expected) { log(error); }', unproven),
            (cleared, '', unverified),
            (cleared, '#[cfg(test)]\n            ' + cleared, unverified),
            (cleared, 'if cfg!(test) { ' + cleared + ' }', unverified),
            (refused, 'if false', unverified),
            (refused, 'if !segments.iter().any(|segment| segment.verified.is_some())', unverified),
            (refused, 'if segments.iter().any(|segment| segment.verified.is_none())', unverified),
            (refused, 'if segments.iter().all(|segment| segment.verified.is_some())', unverified),
            (refused, 'if cfg!(test) && segments.iter().any(|segment| segment.verified.is_some())', unverified),
            (refused, 'if others.iter().any(|segment| segment.verified.is_some())', unverified),
            (refused, '#[cfg(test)]\n        ' + refused, unverified),
        ):
            with self.subTest(text=text, replacement=replacement):
                self.assertEqual(original.count(text), 1)
                self.assertIn(reason, self.errors(original.replace(text, replacement), GATE_MODULE))
        path.write_text(original.replace(admitted, 'let _ = ' + admitted.replace('?', '')) + '''impl WritePermit<'_> { fn confirm_all(&self) {
            self.connection.execute("INSERT INTO training_queue(segment_id,revision) VALUES (?1,?2)", params);
        } }''', encoding='utf-8')
        diagnostic = '\n'.join(check(root))
        self.assertIn('review writes training_queue before admitting an AuthorizedReview', diagnostic)
        self.assertIn('confirm_all writes training_queue before admitting an AuthorizedReview', diagnostic)

    def test_the_review_must_compare_the_stored_transcript_with_the_saved_one(self):
        original = (ROOT / GATE_MODULE).read_text(encoding='utf-8')
        admitted = 'authorization.admit(&current, &expected)?;'
        equality = 'if next != &expected {'
        serialized = 'let body = serde_json::to_string(next)'
        for text in (admitted, equality, serialized):
            self.assertEqual(original.count(text), 1, text)
        reason = 'that compares the stored transcript with the saved one'
        for text, replacement in (
            (admitted, 'authorization.admit(&current, &current)?;'),
            (admitted, 'authorization.admit(&expected, &expected)?;'),
            (admitted, 'authorization.admit(&expected, &current)?;'),
            (admitted, 'authorization.admit(&expected, next)?;'),
            (admitted, 'authorization.admit(next, &expected)?;'),
            (admitted, 'authorization.admit(&current, &current.clone())?;'),
            (admitted, 'authorization.admit(&expected.clone(), &expected)?;'),
            (admitted, 'let copy = current.clone(); authorization.admit(&current, &copy)?;'),
            (admitted, 'let current = expected.clone(); ' + admitted),
            (admitted, '#[cfg(not(test))] let current: Segment = expected.clone(); ' + admitted),
            (admitted, 'let ref current = expected; ' + admitted),
            (admitted, 'let (current, samples) = (Segment::clone(&expected), 1); ' + admitted),
            (admitted, 'let copy = (&expected).clone(); let current = copy; ' + admitted),
            (admitted, 'let current = current.apply(request, samples)?; ' + admitted),
            (admitted, 'current = expected.clone(); ' + admitted),
            (admitted, 'let expected = current.clone(); ' + admitted),
            (admitted, 'let next = &current; authorization.admit(&current, next)?;'),
            (admitted, 'let copy = expected.clone(); authorization.admit(&copy, &expected)?;'),
            (admitted, 'let after = current.apply(request, samples)?; authorization.admit(&after, &expected)?;'),
            (admitted, 'authorization.admit(&current.apply(request, samples)?, &expected)?;'),
            (admitted, 'authorization.admit(&current, &current).map_err(|error| error.to_string())?;'),
            (admitted, 'if let Err(error) = authorization.admit(&current, &current) { return Err(error); }'),
            (admitted, 'if authorization.admit(&current, &current).is_err() { return Err(REFUSED.into()); }'),
            (equality, 'if cfg!(test) && next != &expected {'),
            (equality, 'if next == &expected {'),
            (serialized, 'let body = serde_json::to_string(&forged)'),
        ):
            with self.subTest(replacement=replacement):
                self.assertIn(reason, self.errors(original.replace(text, replacement), GATE_MODULE))
        overwritten = original.replace('let current: Segment =', 'let mut current: Segment =').replace(
            admitted, 'current.verified = expected.verified.clone(); ' + admitted)
        self.assertIn('let mut current: Segment =', overwritten)
        self.assertIn(reason, self.errors(overwritten, GATE_MODULE))
        for text, replacement in (
            (admitted, 'authorization.admit(&current, next)?;'),
            (admitted, 'authorization.admit(&current, &expected,)?;'),
            (admitted, 'let stored = &current; authorization.admit(stored, &expected)?;'),
            (admitted, 'let stored = read_segment(connection, &next.id)?; authorization.admit(&stored, &expected)?;'),
            (admitted, 'if &current == next { return Ok(()); } ' + admitted),
            (equality, 'if samples == 0 || next != &expected {'),
            (equality, 'if expected != *next {'),
            (serialized, 'let body = serde_json::to_string(&expected)'),
        ):
            with self.subTest(replacement=replacement):
                self.assertEqual(self.errors(original.replace(text, replacement), GATE_MODULE), '')

    def test_every_form_that_stops_on_a_refusal_may_write(self):
        write = 'db.execute("UPDATE segments SET body=?1 WHERE id=?2", params);'
        for guard in (
            'authorization.admit(previous, next)?;',
            'authorization.admit(previous, next).map_err(|error| error.to_string())?;',
            'if let Err(error) = authorization.admit(previous, next) { log(&error); return Err(error); }',
            'if authorization.admit(previous, next).is_err() { return Err(REFUSED.into()); }',
            'let count = match kind { Kind::One => { 1 } _ => 2 }; for item in items { log(item); } authorization.admit(previous, next)?;',
        ):
            source = (f"impl WritePermit<'_> {{ fn review(authorization: evidence::AuthorizedReview<'_>, next: &Segment) {{ "
                      f'{guard} let body = serde_json::to_string(next)?; if changed {{ {write} }} }} }}')
            with self.subTest(guard=guard):
                self.assertEqual(self.errors(source, GATE_MODULE), '')
        for guard in (
            'if segments.iter().any(|item| item.verified.is_some()) { return Err(REFUSED.into()); }',
            'if segments.is_empty() || segments.iter().any(|item| item.verified.is_some()) { return Err(REFUSED.into()); }',
        ):
            source = f"impl WritePermit<'_> {{ fn insert(segments: &[Segment]) {{ {guard} for item in segments {{ {write} }} }} }}"
            with self.subTest(guard=guard):
                self.assertEqual(self.errors(source, GATE_MODULE), '')
        single = f"impl WritePermit<'_> {{ fn insert(items: &[Segment]) {{ for item in items {{ if item.verified.is_some() {{ return Err(REFUSED.into()); }} {write} }} }} }}"
        self.assertEqual(self.errors(single, GATE_MODULE), '')

    def test_new_functions_comments_and_types_need_no_approval(self):
        root = self.product_copy()
        for name in (GATE_MODULE, STORE, f'{RUNTIME}/lib.rs'):
            with (root / name).open('a', encoding='utf-8') as out:
                out.write('''
// SQLite reports the row count as i64
pub struct Total(pub i64);
pub fn total(db: &Connection) -> i64 {
    db.query_row("SELECT count(*) FROM segments", [], callback)
}
''')
        self.assertEqual(check(root), [])

    def test_a_nested_function_does_not_inherit_the_permit(self):
        source = '''impl WritePermit<'_> { fn review(authorization: AuthorizedReview<'_>) {
            authorization.admit(previous, next)?;
            fn bypass() { db.execute("UPDATE segments SET body=?1", params); }
        } }'''
        self.assertIn('review::bypass writes segments outside the authorized review gate', self.errors(source, GATE_MODULE))

    def test_a_new_migration_passes_and_is_used_to_inspect_later_sql(self):
        root = self.product_copy()
        self.add_migration(root, '-- labels chosen by the user\n'
                           'CREATE TABLE labels (segment_id TEXT NOT NULL REFERENCES segments(id), name TEXT NOT NULL);\n'
                           "INSERT INTO settings(key,value) VALUES ('labels','on');\nPRAGMA user_version = 5;\n")
        with (root / STORE).open('a', encoding='utf-8') as out:
            out.write('fn labels(db: &Connection) { db.query_row("SELECT name FROM labels", [], callback); }')
        self.assertEqual(check(root), [])

    def test_a_migration_cannot_confirm_text_or_queue_training_without_evidence(self):
        for sql, reason in (
            ("UPDATE segments SET body=json_set(body,'$.verified','forged');", 'writes segments without playback evidence'),
            ("INSERT INTO training_queue(segment_id,revision,recording_revision,status) SELECT id,revision,1,'pending' FROM segments;",
             'rows that were not copied from the replaced queue'),
            ("INSERT INTO training_queue(segment_id,revision,recording_revision,status) VALUES ('forged',1,1,'pending');",
             'rows that were not copied from the replaced queue'),
            ("CREATE TRIGGER t AFTER INSERT ON settings BEGIN UPDATE segments SET body='forged'; END;", 'cannot be applied'),
            ('CREATE VIEW v AS SELECT body FROM segments;', 'cannot be applied'),
        ):
            with self.subTest(sql=sql):
                root = self.product_copy()
                self.add_migration(root, sql)
                with self.assertRaisesRegex(ValueError, 'schema-next.sql: .*' + reason):
                    check(root)

    def test_a_migration_keeps_every_queued_segment_and_revision(self):
        root = self.product_copy()
        path = root / RUNTIME / 'schema-v2.sql'
        original = path.read_text(encoding='utf-8')
        copied, source = 'SELECT segment_id,revision,recording_revision', 'FROM queue_v1;'
        for text, replacement in (
            (copied, 'SELECT segment_id,revision+1,recording_revision'),
            (copied, 'SELECT segment_id,recording_revision,revision'),
            (copied, 'SELECT segment_id,revision,1'),
            (source, "FROM queue_v1 UNION ALL SELECT 'segment-5',1,2,'pending',NULL;"),
            (source, "FROM queue_v1 UNION ALL SELECT segment_id||'-copy',revision,recording_revision,'pending',NULL FROM queue_v1;"),
            (source, "FROM queue_v1 WHERE status!='stale';"),
            (source, 'FROM queue_v1 WHERE revision > 2;'),
            (source, 'FROM queue_v1 WHERE revision > 1;'),
            (source, 'FROM queue_v1 WHERE revision < 1000000;'),
            (source, 'FROM queue_v1 WHERE recording_revision > 2;'),
            (source, 'FROM queue_v1 WHERE recording_revision > 1;'),
            (source, 'FROM queue_v1 WHERE recording_revision < 1000000;'),
            (source, "FROM queue_v1 WHERE NOT (status='complete' AND revision=1);"),
        ):
            with self.subTest(replacement=replacement):
                self.assertEqual(original.count(text), 1)
                path.write_text(original.replace(text, replacement), encoding='utf-8')
                with self.assertRaisesRegex(ValueError, 'schema-v2.sql: migration must keep every training_queue row'):
                    database(root)
        path.write_text(original + 'DROP TABLE training_queue;', encoding='utf-8')
        with self.assertRaisesRegex(ValueError, 'schema-v2.sql: migration must keep training_queue readable'):
            database(root)

    def test_a_migration_may_rebuild_the_queue_and_read_stored_json(self):
        root = self.product_copy()
        self.add_migration(root, '''ALTER TABLE training_queue RENAME TO old_queue;
            CREATE TABLE training_queue (segment_id TEXT PRIMARY KEY, revision INTEGER NOT NULL,
                recording_revision INTEGER NOT NULL, status TEXT NOT NULL, priority INTEGER NOT NULL);
            INSERT INTO training_queue SELECT segment_id,revision,recording_revision,'pending',1 FROM old_queue;
            DROP TABLE old_queue;
            CREATE TABLE lengths (segment_id TEXT PRIMARY KEY, samples INTEGER NOT NULL, label TEXT NOT NULL);
            INSERT INTO lengths SELECT id,json_extract(body,'$.range.end'),json_extract(body,'$.verified.text') FROM segments;''')
        db = database(root)
        self.addCleanup(db.close)
        self.assertEqual(set(db.execute('SELECT samples,label FROM lengths')), {(16_000, 'text')})

    def test_missing_and_linked_migrations_fail_closed(self):
        root = self.product_copy()
        path = root / RUNTIME / 'schema-v4.sql'
        hidden = root / 'hidden.sql'
        path.rename(hidden)
        with self.assertRaises(OSError):
            check(root)
        path.symlink_to(hidden)
        with self.assertRaisesRegex(ValueError, 'must be a regular file'):
            check(root)

    def test_sqlite_handles_quotes_aliases_ctes_and_replacement(self):
        for sql in ['UPDATE "segments" AS s SET "body"=?1 WHERE id=?2',
                    'WITH target AS (SELECT 1) UPDATE segments SET body=?1',
                    'INSERT OR REPLACE INTO "training_queue"(segment_id,revision) VALUES (?1,?2)',
                    '/* leading */ insert\n into training_queue(segment_id,revision) values (?1,?2)']:
            with self.subTest(sql=sql):
                source = 'fn bypass() { db.execute(r###"' + sql + '"###, params); }'
                self.assertIn('outside the authorized review gate', self.errors(source))

    def test_constant_sql_outside_a_function_cannot_hide_a_write(self):
        self.assertIn('<outside function> writes segments', self.errors('const SQL: &str = "UPDATE segments SET body=?1";'))

    def test_trigger_and_view_definitions_are_rejected(self):
        for sql in ("CREATE TRIGGER t AFTER UPDATE ON training_queue BEGIN UPDATE segments SET body='forged'; END",
                    "CREATE TEMP TRIGGER t AFTER UPDATE ON training_queue BEGIN UPDATE segments SET body='forged'; END",
                    "CREATE VIEW v AS SELECT body FROM segments"):
            with self.subTest(sql=sql):
                self.assertIn('defines a trigger or view', self.errors('fn bypass() { db.execute_batch(r###"' + sql + '"###); }'))

    def test_ufcs_and_additional_sql_methods_cannot_hide_concat_sql(self):
        for call in ['Connection::execute(&tx, Q, params)', 'tx.query_one(Q, callback)',
                     'tx.query_row_and_then(Q, params, callback)', 'tx.prepare_with_flags(concat!("UPD","ATE segments SET body=?1"), flags)']:
            with self.subTest(call=call):
                self.assertIn('uses dynamic SQL', self.errors('fn bypass() {' + call + ';}'))

    def test_dynamic_sql_is_rejected_before_it_can_hide_a_write(self):
        for call in ['db.execute(sql, params)', 'db.prepare(&query)', 'db.execute_batch(format!("{}", query))',
                     'db.r#execute(sql, params)', 'Connection::r#execute(&tx, sql, params)']:
            with self.subTest(call=call):
                self.assertIn('uses dynamic SQL', self.errors('fn bypass() {' + call + ';}'))

    def test_queue_identity_updates_cannot_retarget_an_existing_training_job(self):
        for column in ('segment_id', 'revision', 'recording_revision'):
            source = f'fn retarget() {{ db.execute("UPDATE training_queue SET {column}=?1", params); }}'
            with self.subTest(column=column):
                self.assertIn('writes training_queue', self.errors(source))

    def test_connection_opening_sql_references_and_hidden_source_are_rejected(self):
        for source in (
            'fn bypass() { let c = rusqlite::Connection::open(path); }',
            'fn bypass() { <rusqlite::Connection>::open(path); }',
            'fn bypass() { rusqlite::Connection::r#open(path); }',
            'type Db = rusqlite::Connection; fn bypass() { Db::open(path); }',
            'fn bypass() { db.authorizer(None::<fn(rusqlite::hooks::AuthContext)>); }',
            'use rusqlite::Connection as Db; fn bypass() { Db::open_in_memory(); }',
            'fn bypass() { let run = Connection::execute; }',
            'fn bypass() { stringify!(UPDATE segments SET body = ?); }',
            'fn bypass() { include_str!("hidden.sql"); }',
            '#[path="../hidden.rs"] mod ext;',
            'macro_rules! dispatch { ($x:expr,$m:ident) => { $x.$m() } }',
        ):
            with self.subTest(source=source):
                self.assertTrue(self.errors(source))
        for source in (
            'impl Store { fn open() { Connection::open(path); } }',
            '#[cfg(test)] #[path="../fixture.rs"] mod fixture;',
            '#[cfg(test)] mod fixtures { #[path="../fixture.rs"] mod child; }',
            '#[cfg(test)] fn fixture() { Connection::open_in_memory(); include_str!("fixture.sql"); }',
        ):
            with self.subTest(source=source):
                self.assertEqual(self.errors(source), '')

    def test_conditional_module_paths_require_test_only_items(self):
        for attribute in (
            '#[cfg_attr(all(), path="../store_ext.rs")]',
            '#[cfg_attr(feature="external", path="../store_ext.rs")]',
        ):
            source = attribute + ' mod external;'
            self.assertIn('cannot use #[path]', self.errors(source))
            self.assertEqual(self.errors('#[cfg(test)] ' + source), '')
        self.assertEqual(self.errors('fn normal() { let path = "audio"; }'), '')

    def test_reads_state_updates_comments_and_literal_examples_remain_allowed(self):
        source = '''fn work() {
            // db.execute("UPDATE segments SET body=?1", params);
            db.query_row("SELECT body FROM segments WHERE id=?1", params, callback);
            db.execute("UPDATE training_queue SET status='running' WHERE segment_id=?1", params);
            db.execute_batch("DROP TRIGGER fixture;");
            let text = "an example: UPDATE segments SET body=?1";
        }'''
        self.assertEqual(self.errors(source), '')

    def test_prepared_statement_parameters_are_data_and_local_shadowing_is_respected(self):
        source = '''fn marks() {
            let mut s = tx.prepare_cached("INSERT INTO settings(key,value) VALUES (?1,?2)")?;
            for mark in marks { s.execute(params![mark.id, "UPDATE segments SET body='example'"])?; }
            let mut read = tx.prepare("SELECT value FROM settings WHERE key=?1")?;
            read.query_row(["key"], callback)?;
            { let s = connection; s.execute(sql, params); }
            s.execute(params)?;
        }'''
        diagnostic = self.errors(source)
        self.assertEqual(diagnostic.count('uses dynamic SQL'), 1, diagnostic)
        self.assertNotIn('writes segments', diagnostic)
        self.assertIn('uses dynamic SQL', self.errors('fn bypass() { let s = choose(prepare); s.execute(sql, params); }'))
        self.assertIn('writes segments', self.errors('fn bypass() { let mut s = tx.prepare("UPDATE segments SET body=?1")?; s.execute(params)?; }'))

    def test_sql_arguments_are_inspected_after_transaction_control_or_empty_prefixes(self):
        for prefix in ('SAVEPOINT a;', 'VALUES(1);', ';'):
            source = f'fn bypass() {{ db.execute_batch("{prefix} UPDATE segments SET body=?1;"); }}'
            with self.subTest(prefix=prefix):
                self.assertIn('writes segments', self.errors(source))
        self.assertEqual(self.errors('fn normal() { db.execute_batch("; SAVEPOINT a; SELECT 1; RELEASE a;"); }'), '')

    def test_raw_statement_apis_are_rejected_everywhere(self):
        for source in (
            'fn bypass() { rusqlite::Batch::new(&tx, &sql); }',
            'fn bypass() { statement.raw_execute(); }',
            'fn bypass() { statement.raw_bind_parameter(1, value); }',
        ):
            with self.subTest(source=source):
                for path in (PATH, GATE_MODULE):
                    self.assertIn('raw SQL API', self.errors(source, path))

    def test_multiple_statements_and_unparseable_sql_fail_closed(self):
        self.assertIn('writes segments', self.errors('fn f() { db.execute_batch("SELECT 1; UPDATE segments SET body=?1;"); }'))
        self.assertIn('cannot be inspected', self.errors('fn f() { db.execute("UPDATE segments SET", params); }'))

    def test_rust_escapes_in_non_sql_literals_do_not_affect_sql_inspection(self):
        source = r'''fn normal() {
            let bom = "\u{FEFF}";
            let control = "\x7f";
            let zero = "\0";
            let quote = "\'";
            db.query_row("SELECT 1", [], callback);
        }'''
        self.assertEqual(self.errors(source), '')
        escaped = r'''fn bypass() { db.execute("\x55PDATE segments SET body=?1", params); }'''
        self.assertIn('writes segments', self.errors(escaped))
        bad = r'''fn bypass() { db.execute("UPDATE segments SET body='\q'", params); }'''
        diagnostic = self.errors(bad)
        self.assertIn(PATH + ':1:', diagnostic)
        self.assertIn('invalid Rust SQL literal', diagnostic)

    def test_schema_includes_are_limited_to_adjacent_files_in_store_open(self):
        source = 'impl Store { fn open() { db.execute_batch(include_str!("schema-v4.sql")); } }'
        self.assertEqual(self.errors(source), '')
        for changed, path in (
            (source.replace('schema-v4.sql', '../../hidden.sql'), PATH),
            (source.replace('schema-v4.sql', 'schema-v4.txt'), PATH),
            (source.replace('fn open', 'fn repair'), PATH),
            (source, GATE_MODULE),
        ):
            with self.subTest(changed=changed, path=path):
                self.assertIn('uses dynamic SQL', self.errors(changed, path))


if __name__ == '__main__':
    unittest.main()
