"""Exercise Cargo's interpretation of dependency aliases, platforms and kinds without compiling."""

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from check_crate_boundaries import (
    host_adapter_errors, host_build_errors, host_ipc_errors, host_start_errors,
    ui_bridge_errors, ui_html_errors, ui_output_errors,
)
from ui_entry import trunk_entry_errors

CHECK = Path(__file__).with_name("check_crate_boundaries.py").resolve()
HOST = "app/src-tauri"
START = '''use ipc::register_commands;

pub fn run() {
    let builder = tauri::Builder::default().setup(|app| {
        app.manage(open(app)?);
        Ok(())
    });
    register_commands(builder)
        .build(tauri::generate_context!())
        .expect("start")
        .run(app_event);
}
'''
WINDOW_CHECK = re.compile(r'commands::trusted[^;]*;')


class DependencyBoundaries(unittest.TestCase):
    def setUp(self):
        scratch = CHECK.parent.parent / ".tmp" / "architecture-tests"
        scratch.mkdir(parents=True, exist_ok=True)
        temp = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "Cargo.toml").write_text('[workspace]\nmembers = ["*layer", "app/src-tauri"]\nresolver = "3"\n')
        for layer in ("core", "asr", "ui", "runtime"):
            self.crate(f"{layer}-layer", f"seamone-{layer}")
        self.crate(HOST, "seamone")
        self.host = self.root / HOST
        self.host_adapter = self.host / 'src/ipc.rs'
        self.approved_host_adapter = (CHECK.parent.parent / HOST / 'src/ipc.rs').read_text(encoding='utf-8')
        self.host_adapter.write_text(self.approved_host_adapter, encoding='utf-8')
        self.host_entry = self.host / 'src/lib.rs'
        self.product_entry = (CHECK.parent.parent / HOST / 'src/lib.rs').read_text(encoding='utf-8')
        self.host_entry.write_text(self.product_entry, encoding='utf-8')
        self.host_build = self.host / 'build.rs'
        self.host_build.write_text((CHECK.parent.parent / HOST / 'build.rs').read_text(encoding='utf-8'), encoding='utf-8')
        self.add("runtime-layer", '[features]\ntest-support = []\n')
        self.ui = self.root / 'ui-layer'
        self.trunk = self.ui / 'Trunk.toml'
        self.trunk.write_text(
            '[build]\ntarget = "index.html"\ndist = "dist"\n[serve]\nport = 1420\nopen = false\n',
            encoding='utf-8',
        )
        self.page = self.ui / 'index.html'
        self.approved_page = (CHECK.parent.parent / 'app/ui/index.html').read_text(encoding='utf-8')
        self.page.write_text(self.approved_page, encoding='utf-8')
        self.tauri = self.root / HOST / 'tauri.conf.json'
        self.tauri.write_text(
            '{"build":{"beforeDevCommand":{"script":"trunk serve","cwd":"../../ui-layer"},'
            '"devUrl":"http://localhost:1420",'
            '"beforeBuildCommand":{"script":"trunk build --release","cwd":"../../ui-layer"},'
            '"frontendDist":"../../ui-layer/dist"}}',
            encoding='utf-8',
        )

    def crate(self, folder, name):
        path = self.root / folder
        (path / "src").mkdir(parents=True)
        (path / "src/lib.rs").touch()
        (path / "Cargo.toml").write_text(f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n')

    def add(self, folder, toml):
        with (self.root / folder / "Cargo.toml").open("a") as out:
            out.write(toml)

    def check(self):
        return subprocess.run([sys.executable, CHECK], cwd=self.root, capture_output=True, text=True)

    def fl_round_crates(self, *, server="server"):
        manifest = self.root / "Cargo.toml"
        text = manifest.read_text()
        manifest.write_text(text.replace('"app/src-tauri"]',
            f'"app/src-tauri", "client", "crates/seamone-fl-contract", "{server}"]'))
        self.crate("client", "seamone-client")
        self.crate("crates/seamone-fl-contract", "seamone-fl-contract")
        self.crate(server, "seamone-server")

    def test_fl_client_and_server_accept_the_shared_round_key_only(self):
        self.fl_round_crates()
        for role in ("client", "server"):
            self.add(role, '[dependencies]\nseamone-fl-contract = {path="../crates/seamone-fl-contract"}\n')
        positive = self.check()
        self.assertEqual(positive.returncode, 0, positive.stderr)
        self.add("server", 'data = {package="seamone-core", path="../core-layer"}\n')
        negative = self.check()
        self.assertEqual(negative.returncode, 1, negative.stderr)
        self.assertIn("seamone-server -> seamone-core", negative.stderr)

    def test_fl_server_cannot_live_in_the_phone_app(self):
        self.fl_round_crates(server="phone")
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("place seamone-server at server/Cargo.toml", result.stderr)

    def test_runtime_reaches_the_round_contract_through_the_client(self):
        self.fl_round_crates()
        for role in ("client", "server"):
            self.add(role, '[dependencies]\nseamone-fl-contract = {path="../crates/seamone-fl-contract"}\n')
        self.add("runtime-layer", '[dependencies]\nseamone-client = {path="../client"}\n')
        self.add(HOST, '[dependencies]\nseamone-runtime = {path="../../runtime-layer"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_no_app_layer_can_import_the_server(self):
        self.fl_round_crates()
        for folder, path in ((HOST, "../../server"), ("ui-layer", "../server"), ("runtime-layer", "../server")):
            self.add(folder, f'[dependencies]\nbackend = {{package="seamone-server", path="{path}"}}\n')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        for name in ("seamone", "seamone-ui", "seamone-runtime"):
            self.assertIn(f"{name} -> seamone-server (normal", result.stderr)

    def test_the_round_contract_cannot_depend_on_either_side(self):
        self.fl_round_crates()
        self.add("crates/seamone-fl-contract", '[dependencies]\nseamone-client = {path="../../client"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("seamone-fl-contract -> seamone-client", result.stderr)

    def test_ui_can_use_domain(self):
        self.add("ui-layer", '[dependencies]\ndomain = {package="seamone-core", path="../core-layer"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def add_component(self, folder, name):
        self.crate(folder, name)
        root_manifest = self.root / "Cargo.toml"
        root_manifest.write_text(
            root_manifest.read_text().replace('members = [', f'members = ["{folder}", '),
        )

    def test_apps_use_a_shared_client_and_server_uses_common_types(self):
        self.add_component("desktop", "seamone-desktop")
        self.add_component("phone", "seamone-phone")
        self.add_component("client", "seamone-client")
        self.add_component("server", "seamone-server")
        for app in ("desktop", "phone"):
            self.add(app, '[dependencies]\ntraining = {package="seamone-client", path="../client"}\n')
        self.add_component("crates/seamone-fl-contract", "seamone-fl-contract")
        for component in ("client", "server"):
            self.add(component, '[dependencies]\nseamone-fl-contract = {path="../crates/seamone-fl-contract"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_component_rejects_an_aliased_platform_specific_cross_app_dependency(self):
        self.add_component("desktop", "seamone-desktop")
        self.add_component("phone", "seamone-phone")
        self.add("desktop", """[target.'cfg(target_os = "ios")'.dependencies]
delegate = {package="seamone-phone", path="../phone"}
""")
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('seamone-desktop -> seamone-phone (normal, cfg(target_os = "ios"))', result.stderr)
        self.assertIn("desktop/ cannot import this package", result.stderr)

    def test_neither_app_can_import_the_other(self):
        self.add_component("desktop", "seamone-desktop")
        self.add_component("phone", "seamone-phone")
        self.assertEqual(self.check().returncode, 0)
        for app, other in (("desktop", "phone"), ("phone", "desktop")):
            manifest = self.root / app / "Cargo.toml"
            original = manifest.read_text()
            self.add(app, f'[dependencies]\nother = {{package="seamone-{other}", path="../{other}"}}\n')
            result = self.check()
            manifest.write_text(original)
            with self.subTest(app=app):
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(f"{app}/ cannot import this package", result.stderr)

    def test_component_rejects_server_implementation_in_apps_and_client(self):
        self.add_component("desktop", "seamone-desktop")
        self.add_component("phone", "seamone-phone")
        self.add_component("client", "seamone-client")
        self.add_component("server", "seamone-server")
        for component, dependency_kind in (
            ("desktop", "dependencies"), ("phone", "dev-dependencies"), ("client", "build-dependencies"),
        ):
            self.add(component, f'[{dependency_kind}]\nbackend = {{package="seamone-server", path="../server"}}\n')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        for component in ("desktop", "phone", "client"):
            self.assertIn(f"seamone-{component} -> seamone-server", result.stderr)
            self.assertIn(f"{component}/ cannot import this package", result.stderr)

    def test_component_rejects_client_implementation_in_server(self):
        self.add_component("client", "seamone-client")
        self.add_component("server", "seamone-server")
        self.add("server", '[dependencies]\ntraining = {package="seamone-client", path="../client"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("server/ cannot import this package", result.stderr)

    def test_component_cannot_substitute_a_registry_client_for_the_workspace_client(self):
        self.add_component("desktop", "seamone-desktop")
        self.add("desktop", '[dependencies]\ntraining = {package="seamone-client", version="0.1"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("depend on the workspace copy of seamone-client", result.stderr)

    def test_component_requires_its_repository_folder(self):
        self.add_component("phone/nested", "seamone-server-transport")
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("move seamone-server-transport into the repository server/ directory", result.stderr)

    def test_component_rejects_rust_source_imported_from_a_different_folder(self):
        self.add_component("desktop", "seamone-desktop")
        self.add_component("phone", "seamone-phone")
        (self.root / "desktop/src/lib.rs").write_text(
            '#[path = "../../phone/src/lib.rs"]\nmod other_app;\n',
        )
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("desktop source cannot override a module path", result.stderr)

    def test_host_reports_registration_outside_the_catalog_adapter(self):
        (self.host / 'src/lib.rs').write_text(
            '#[cfg_attr(unix, tauri::r#command)]\n'
            'fn alternate() {}\n'
            'fn change() { builder.r#invoke_handler(tauri::generate_handler![alternate]); }\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/lib.rs: 1: Tauri command registration belongs in src/ipc.rs', result.stderr)
        self.assertEqual(result.stderr.count('src/lib.rs: 3: Tauri command registration belongs in src/ipc.rs'), 2)

    def test_host_shared_command_reference_and_string_do_not_register_handlers(self):
        self.host_entry.write_text(
            self.product_entry + 'use seamone_core::ipc::command;\nconst LABEL: &str = "invoke_handler";\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_host_reports_separate_plugin_registration_in_uppercase_rust_source(self):
        (self.host / 'src/plugin.RS').write_text(
            'impl<R: tauri::Runtime> tauri::plugin::Plugin<R> for Probe {\n'
            '    fn extend_api(&mut self, _: tauri::ipc::Invoke<R>) -> bool { false }\n'
            '}\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/plugin.RS: 2: Tauri command registration belongs in src/ipc.rs', result.stderr)

    def test_host_build_script_content_and_cargo_target_are_checked(self):
        self.assertEqual(self.check().returncode, 0)
        original = self.host_build.read_text(encoding='utf-8')
        self.host_build.write_text(original + '\n// platform note\nfn extra_platform_flag() {}\n', encoding='utf-8')
        self.assertEqual(self.check().returncode, 0)
        self.host_build.write_text(original.replace('seamone_core::ipc::COMMAND_NAMES', '&["raw_command"]'), encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('build.rs: the build script must create command permissions', result.stderr)
        self.assertTrue(list(host_build_errors(original + 'fn more() { manifest.commands(&["raw"]); }')))
        self.host_build.write_text(original, encoding='utf-8')
        manifest = self.host / 'Cargo.toml'
        old = manifest.read_text(encoding='utf-8')
        manifest.write_text(old.replace('[package]\n', '[package]\nbuild = "other.rs"\n'), encoding='utf-8')
        (self.host / 'other.rs').touch()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('other.rs: the host build script must be the regular build.rs file', result.stderr)
        manifest.write_text(old.replace('[package]\n', '[package]\nbuild = false\n'), encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('build.rs: Cargo must run the checked host build script', result.stderr)

    def test_host_adapter_must_check_the_window_before_every_generated_handler(self):
        guard = 'commands::trusted(&window)?;'
        unchecked, count = WINDOW_CHECK.subn('', self.approved_host_adapter)
        self.assertEqual(count, 1)
        self.host_adapter.write_text(unchecked, encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('each generated handler must call commands::trusted', result.stderr)
        dispatch = 'commands::$handler(window, args).await'
        late = unchecked.replace(dispatch, f'let reply = {dispatch}; {guard} reply')
        self.assertNotEqual(late, unchecked)
        self.assertIn('each generated handler', '\n'.join(host_adapter_errors(late)))
        for conditional in (
            '#[cfg(test)]\n            ' + guard,
            '#[cfg_attr(all(), cfg(test))] ' + guard,
            'if cfg!(test) { ' + guard + ' }',
            'let check = || { ' + guard + ' Ok(()) };',
            'let _ = commands::trusted(&window);',
            'commands::trusted(&window).ok();',
        ):
            with self.subTest(conditional=conditional):
                changed = WINDOW_CHECK.sub(lambda _: conditional, self.approved_host_adapter)
                self.assertIn('each generated handler', '\n'.join(host_adapter_errors(changed)))

    def test_host_adapter_registers_only_the_shared_catalog(self):
        source = self.approved_host_adapter
        for original, bypass, reason in (
            ('$($handler,)*', 'raw_command,\n                $($handler,)*',
             'accepts only handlers from the shared IPC catalog'),
            ('macro_rules! host_commands', '#[tauri::command] async fn raw_command() {}\nmacro_rules! host_commands',
             'must be generated from the shared IPC catalog'),
            ('seamone_core::with_ipc_commands!(host_commands);', 'host_commands!(shared {} desktop_capture {});',
             'must register the shared IPC catalog'),
            ('builder.invoke_handler(tauri::generate_handler![', 'drop(tauri::generate_handler![',
             'must register the shared IPC catalog'),
        ):
            with self.subTest(bypass=bypass):
                changed = source.replace(original, bypass)
                self.assertNotEqual(changed, source)
                self.assertIn(reason, '\n'.join(host_adapter_errors(changed)))

    def test_host_adapter_expands_the_registration_macro_only_from_the_shared_catalog(self):
        source = self.approved_host_adapter
        catalog = 'seamone_core::with_ipc_commands!(host_commands);'
        empty = 'host_commands!(shared {} desktop_capture {});'
        self.assertEqual(source.count(catalog), 1)
        for bypass in (
            '#[cfg(test)]\n' + catalog + '\n#[cfg(not(test))]\n' + empty,
            '#[cfg(test)]\n' + catalog,
            '#[cfg_attr(all(), cfg(test))] ' + catalog,
            '#[cfg(test)]\n::' + catalog,
            '#[cfg(test)] mod catalog { ' + catalog + ' }',
            catalog + '\nmod product { ' + empty + ' }',
            'macro_rules! ignore { ($($text:tt)*) => {}; }\nseamone_core::with_ipc_commands!(ignore);\n' + empty,
            'macro_rules! with_ipc_commands { ($name:ident) => { $name!(shared {} desktop_capture {}); }; }\n'
            'with_ipc_commands!(host_commands);',
        ):
            with self.subTest(bypass=bypass):
                self.assertIn('must register the shared IPC catalog', '\n'.join(host_adapter_errors(source.replace(catalog, bypass))))
        definition = 'pub(super) fn register_commands<'
        self.assertEqual(source.count(definition), 1)
        replaced = source.replace(definition, '#[cfg(not(debug_assertions))] pub(super) use crate::raw::same as register_commands;\n'
                                  '        #[cfg(debug_assertions)] ' + definition)
        self.assertIn('must register the shared IPC catalog', '\n'.join(host_adapter_errors(replaced)))
        renamed = source.replace('host_commands', 'catalog_commands')
        self.assertNotEqual(renamed, source)
        self.assertEqual(list(host_adapter_errors(renamed)), [])

    def test_host_adapter_registers_both_catalog_groups_without_another_condition(self):
        source = self.approved_host_adapter
        shared, capture = '$($handler,)*', '$(#[cfg(native_capture)] $capture_handler,)*'
        for original, bypass in (
            (shared, ''),
            (capture, ''),
            (shared, '$(#[cfg(test)] $handler,)*'),
            (capture, '$(#[cfg(test)] $capture_handler,)*'),
            (capture, '$(#[cfg(native_capture)] #[cfg(test)] $capture_handler,)*'),
            (shared, '$(#[cfg(native_capture)] $handler,)*'),
            (shared, capture),
        ):
            with self.subTest(original=original, bypass=bypass):
                self.assertEqual(source.count(original), 1)
                self.assertIn('must register every shared and desktop_capture handler',
                              '\n'.join(host_adapter_errors(source.replace(original, bypass))))
        empty = source.replace(shared, '').replace(capture, '')
        self.assertIn('must register every shared and desktop_capture handler', '\n'.join(host_adapter_errors(empty)))

    def test_host_adapter_always_returns_the_registered_builder(self):
        source = self.approved_host_adapter
        call = 'builder.invoke_handler('
        self.assertEqual(source.count(call), 1)
        for bypass in ('#[cfg(test)]\n            ' + call, 'let _ = ' + call,
                       'if !cfg!(test) { return builder; }\n            ' + call):
            with self.subTest(bypass=bypass):
                self.assertIn('must register the shared IPC catalog', '\n'.join(host_adapter_errors(source.replace(call, bypass))))

    def test_host_adapter_accepts_ordinary_changes_without_an_approval(self):
        source = self.approved_host_adapter
        renamed = source.replace('$handler', '$command_handler').replace('$capture_handler', '$recording_handler')
        self.assertNotEqual(renamed, source)
        for changed in (
            source + '\n// why the adapter reads the body itself\npub(super) fn is_json(body: &InvokeBody) -> bool { matches!(body, InvokeBody::Json(_)) }\n',
            WINDOW_CHECK.sub('commands::trusted(&window)?;', source),
            WINDOW_CHECK.sub('commands::trusted::<command::$command, R>(&window)?;', source),
            source.replace('builder.invoke_handler(', 'let builder = builder.manage(7_u8);\n            builder.invoke_handler('),
            renamed,
        ):
            with self.subTest(changed=changed):
                self.assertEqual(list(host_adapter_errors(changed)), [])

    def test_product_start_without_the_shared_registration_fails_the_boundary_command(self):
        self.host_entry.write_text(START, encoding='utf-8')
        accepted = self.check()
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        self.host_entry.write_text(START.replace('register_commands(builder)', 'builder'), encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/lib.rs: run() must build the app from register_commands(builder)', result.stderr)

    def test_product_start_rejects_registrations_that_do_not_reach_the_running_app(self):
        call, context = 'register_commands(builder)', '.build(tauri::generate_context!())'
        self.assertEqual(list(host_start_errors(START)), [])
        for replacement in (
            '// register_commands(builder)\n    builder',
            'let _ = "register_commands(builder)";\n    builder',
            'let _ = register_commands(tauri::Builder::default());\n    builder',
            '#[cfg(test)]\n    let _ = register_commands(tauri::Builder::default());\n    builder',
            'if cfg!(debug_assertions) { register_commands(builder)' + context + '; }\n    builder',
            '#[cfg(test)]\n    ' + call,
            '#[cfg(test)]\n    let _ = ' + call,
            'let start = || ' + call,
            'let _ = register_commands(tauri::Builder::default())' + context + ';\n    builder',
        ):
            with self.subTest(replacement=replacement):
                self.assertTrue(list(host_start_errors(START.replace(call, replacement))))
        renamed = START.replace('pub fn run()', 'pub fn unused()')
        self.assertTrue(list(host_start_errors(renamed + 'pub fn run() {}')))

    def test_product_start_cannot_leave_run_before_the_app_starts(self):
        call = '    register_commands(builder)'
        self.assertEqual(self.product_entry.count(call), 1)
        self.assertEqual(START.count(call), 1)
        for exit_first in (
            'if !cfg!(test) { return; }',
            '#[cfg(not(test))]\n    return;',
            'if cfg!(test) { trace(); } else { return }',
            'match cfg!(test) { true => {} false => return, }',
            'let _ = cfg!(test) || { return; };',
            'let Some(_) = option_env!("SEAMONE_START") else { return; };',
            'if !cfg!(test) { std::process::exit(0); }',
            'if !cfg!(test) { std::process::abort(); }',
            'if !cfg!(test) { Err("skipped")?; }',
            'let skip: fn() = || {}; if !cfg!(test) { return skip(); }',
        ):
            for source in (START, self.product_entry):
                with self.subTest(exit_first=exit_first, product=source is not START):
                    changed = source.replace(call, '    ' + exit_first + '\n' + call)
                    self.assertIn('without returning or exiting before it', '\n'.join(host_start_errors(changed)))
        inside = START.replace(call, '    register_commands({ if !cfg!(test) { return; } builder })')
        self.assertIn('without returning or exiting before it', '\n'.join(host_start_errors(inside)))

    def test_product_start_accepts_exits_that_only_leave_a_closure_or_nested_function(self):
        call, setup = '    register_commands(builder)', 'app.manage(open(app)?);'
        self.assertEqual(START.count(setup), 1)
        for changed in (
            START.replace(setup, 'if app.is_hidden() { return Ok(()); }\n        ' + setup),
            START.replace(call, '    let report = |error| -> Result<(), String> { return Err(error); };\n' + call),
            START.replace(call, '    let ready = move || return true;\n' + call),
            START.replace(call, '    watch(7, |event| match event { Event::Quit => { return; } _ => log(event) });\n' + call),
            START.replace(call, '    spawn(async move { if load().await.is_err() { return; } });\n' + call),
            START.replace(call, '    fn hidden(level: u8) -> bool { if level > 7 { return true; } false }\n' + call),
            START.replace(call, '    let settings = read_settings()?;\n' + call),
        ):
            with self.subTest(changed=changed):
                self.assertNotEqual(changed, START)
                self.assertEqual(list(host_start_errors(changed)), [])

    def test_product_start_must_run_the_app_it_builds(self):
        run = '\n        .run(app_event)'
        self.assertIn(run, START)
        for replacement in ('', '\n        .handle()', ';\n    other.run(app_event)'):
            with self.subTest(replacement=replacement):
                self.assertTrue(list(host_start_errors(START.replace(run, replacement))))

    def test_product_start_cannot_replace_the_imported_registration(self):
        for source in (
            'fn register_commands<B>(builder: B) -> B { builder }',
            'use crate::other::identity as register_commands;',
            'fn run() { let register_commands = |builder| builder; }',
            'const register_commands: fn(Builder) -> Builder = std::convert::identity;',
        ):
            with self.subTest(source=source):
                self.assertIn('imported from src/ipc.rs', '\n'.join(host_ipc_errors(source)))
        call = 'register_commands(builder)'
        for shadow in ('let (register_commands,) = (std::convert::identity,);',
                       'let Hooks { register_commands } = hooks();',
                       'use crate::other::register_commands;'):
            with self.subTest(shadow=shadow):
                changed = START.replace(call, shadow + '\n    ' + call)
                self.assertIn('imported from src/ipc.rs', '\n'.join(host_start_errors(changed)))

    def test_product_start_accepts_ordinary_changes_without_an_approval(self):
        call = 'register_commands(builder)'
        for changed in (
            self.product_entry,
            self.product_entry + '\npub fn version() -> &\'static str { env!("CARGO_PKG_VERSION") }\n',
            START.replace(call, call + '\n        .manage(7_u8)'),
            START.replace(call, call + '\n        .manage::<Volume>(Volume(7))'),
            START.replace(call, '// window state\n    if cfg!(debug_assertions) { trace(); }\n    ' + call),
            START.replace('.expect("start")', '.map_err(report)?'),
            START.replace('.run(app_event)', '.run(|app, event| { if quits(&event) { return; } app_event(app, event); })'),
        ):
            with self.subTest(changed=changed):
                self.assertEqual([*host_start_errors(changed), *host_ipc_errors(changed)], [])

    def test_host_adapter_cannot_be_missing_or_linked(self):
        self.host_adapter.unlink()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/ipc.rs: the checked host IPC adapter must be a regular file', result.stderr)
        external = self.root / 'external.rs'
        external.write_text(self.approved_host_adapter, encoding='utf-8')
        self.host_adapter.symlink_to(external)
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/ipc.rs: host source must be stored under src without symlinks', result.stderr)

    def test_host_cannot_load_rust_outside_the_checked_sources(self):
        (self.host / 'src/lib.rs').write_text(
            '#[path = "../external.rs"] mod alternate;\ninclude!("../external.rs");\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('src/lib.rs: 1: host source cannot override a module path', result.stderr)
        self.assertIn('src/lib.rs: 2: host source cannot use include!', result.stderr)
        self.add(HOST, '[lib]\npath = "external.rs"\n')
        (self.host / 'external.rs').touch()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('external.rs: host product Rust targets must start under src', result.stderr)

    def test_ui_cannot_alias_engine_on_another_platform(self):
        self.add("ui-layer", """[target.'cfg(target_os = "ios")'.dependencies]
engine = {package="seamone-asr", path="../asr-layer", optional=true}
""")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("seamone-ui -> seamone-asr", result.stderr)
        self.assertIn("ios", result.stderr)

    def test_domain_cannot_hide_io_in_build_or_dev_dependencies(self):
        self.add("core-layer", '[build-dependencies]\nserde_json = "1"\n[dev-dependencies]\ndb = {package="rusqlite", version="0.39"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("seamone-core -> serde_json (build", result.stderr)
        self.assertIn("seamone-core -> rusqlite (dev", result.stderr)

    def test_ui_cannot_access_native_plugin_directly(self):
        self.add("ui-layer", '[dependencies]\nfilesystem = {package="tauri-plugin-fs", version="2"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("import tauri-plugin-fs in seamone", result.stderr)

    def test_ui_cannot_substitute_the_registry_for_the_workspace_domain(self):
        self.add("ui-layer", '[dependencies]\ndomain = {package="seamone-core", version="0.1"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("depend on the workspace copy of seamone-core", result.stderr)

    def test_new_workspace_crate_needs_an_explicit_boundary(self):
        self.crate("extra-layer", "bridge")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("classify workspace crate bridge", result.stderr)

    def test_host_uses_runtime_instead_of_engine(self):
        self.add(HOST, '[dependencies]\nengine = {package="seamone-asr", path="../../asr-layer"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("seamone_runtime::LibraryService", result.stderr)

    def test_host_cannot_own_sqlite_or_wav_io(self):
        for dependency in ("rusqlite", "hound"):
            with self.subTest(dependency=dependency):
                manifest = self.root / HOST / "Cargo.toml"
                original = manifest.read_text()
                try:
                    self.add(HOST, f'[dependencies]\n{dependency} = "*"\n')
                    result = self.check()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("seamone-runtime", result.stderr)
                    self.assertIn("seamone_runtime::LibraryService", result.stderr)
                finally:
                    manifest.write_text(original)

    def test_runtime_cannot_import_tauri_even_as_a_gated_alias(self):
        self.add("runtime-layer", '[target.\'cfg(target_os="ios")\'.build-dependencies]\nshell = {package="tauri", version="2"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("import tauri in seamone", result.stderr)

    def test_host_can_use_runtime_and_runtime_can_use_engine(self):
        self.add(HOST, '[dependencies]\nservice = {package="seamone-runtime", path="../../runtime-layer"}\n')
        self.add("runtime-layer", '[dependencies]\nengine = {package="seamone-asr", path="../asr-layer"}\n')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_ui_can_decode_runtime_playback_wav(self):
        self.add("ui-layer", '[dependencies]\nhound = "3.5.1"\n')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_host_cannot_use_an_unlisted_native_dependency(self):
        self.add(HOST, '[dependencies]\nsqlite = {package="libsqlite3-sys", version="*"}\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("put native work in seamone-runtime", result.stderr)

    def test_support_is_only_allowed_on_the_host_dev_edge(self):
        for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
            with self.subTest(kind=kind):
                path = self.root / HOST / "Cargo.toml"
                original = path.read_text()
                try:
                    self.add(HOST, f'[{kind}]\nservice = {{package="seamone-runtime", path="../../runtime-layer", features=["test-support"]}}\n')
                    result = self.check()
                    self.assertEqual(result.returncode == 0, kind == "dev-dependencies", result.stderr)
                finally:
                    path.write_text(original)

    def test_support_cannot_be_forwarded_by_a_product_feature(self):
        self.add(HOST, '[dependencies]\nservice = {package="seamone-runtime", path="../../runtime-layer"}\n[features]\ndefault=["service/test-support"]\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("test-support belongs only", result.stderr)

    def test_support_cannot_be_a_runtime_default(self):
        self.add("runtime-layer", 'default=["test-support"]\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("test-support belongs only", result.stderr)

    def test_ui_cannot_enable_browser_output_through_gated_aliased_dependencies(self):
        for kind in ['dependencies', 'build-dependencies', 'target.\'cfg(target_os="ios")\'.dev-dependencies']:
            for feature in ['HtmlAudioElement', 'HtmlMediaElement']:
                with self.subTest(kind=kind, feature=feature):
                    path = self.root / 'ui-layer/Cargo.toml'
                    original = path.read_text()
                    try:
                        self.add('ui-layer', f'[{kind}]\nbrowser = {{package="web-sys",version="0.3",features=["{feature}"]}}\n')
                        result = self.check()
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn('UI web-sys output feature', result.stderr)
                    finally:
                        path.write_text(original)

    def test_ui_cannot_forward_optional_web_output_but_can_render_waveforms(self):
        self.add('ui-layer', '[dependencies]\nbrowser = {package="web-sys",version="0.3",features=["CanvasRenderingContext2d"],optional=true}\n')
        self.assertEqual(self.check().returncode, 0)
        self.add('ui-layer', '[features]\nplayback=["browser?/HtmlMediaElement"]\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('UI web-sys output feature', result.stderr)

    def test_ui_media_tags_types_and_javascript_are_rejected_even_if_transitive_bindings_exist(self):
        for source in ['view! { <audio autoplay=true/> }', 'view! { <video/> }',
                       'use web_sys::HtmlAudioElement as Player;', 'leptos::html::Audio',
                       '#[wasm_bindgen(inline_js = "new Audio()")]',
                       'element.set_inner_html(r#"<audio src=x>"#)']:
            with self.subTest(source=source):
                self.assertTrue(list(ui_output_errors(source)))
        self.assertEqual(list(ui_output_errors('// HtmlAudioElement\nlet caption = "audio recording"; view! { <canvas/> }')), [])

    def test_ui_source_scan_is_part_of_the_cargo_boundary_command(self):
        source = self.root / 'ui-layer/src/lib.rs'
        source.write_text('fn player() { let _ = web_sys::HtmlMediaElement::play; }')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('UI media API is forbidden', result.stderr)

    def test_typed_ui_bridge_is_the_only_direct_tauri_binding(self):
        ui = self.root / 'ui-layer'
        bridge = ui / 'src/api/tauri.rs'
        bridge.parent.mkdir()
        approved = (CHECK.parent.parent / 'app/ui/src/api/tauri.rs').read_text(encoding='utf-8')
        bridge.write_text(approved, encoding='utf-8')
        fixture = ui / 'tests/fixture.mjs'
        fixture.parent.mkdir()
        fixture.write_text('window.__TAURI__ = { core: { invoke() {} } };', encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

        duplicate = ui / 'src/feature/api/tauri.rs'
        duplicate.parent.mkdir(parents=True)
        duplicate.write_text(approved, encoding='utf-8')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('src/feature/api/tauri.rs:', result.stderr)
        self.assertIn('direct Tauri access is forbidden', result.stderr)

    def test_existing_typed_bridge_cannot_invoke_a_raw_command_name(self):
        bridge = self.root / 'ui-layer/src/api/tauri.rs'
        bridge.parent.mkdir()
        approved = (CHECK.parent.parent / 'app/ui/src/api/tauri.rs').read_text(encoding='utf-8')
        raw = 'invoke("get_library", args)'
        bypass = approved.replace('invoke(C::NAME, args)', raw)
        self.assertNotEqual(bypass, approved)
        bridge.write_text(bypass, encoding='utf-8')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        line = bypass.count('\n', 0, bypass.index(raw)) + 1
        self.assertIn(f'src/api/tauri.rs: {line}: the Tauri binding accepts only a typed command NAME', result.stderr)

    def test_typed_bridge_accepts_only_names_of_shared_commands(self):
        approved = (CHECK.parent.parent / 'app/ui/src/api/tauri.rs').read_text(encoding='utf-8')
        call, bound, shared = 'invoke(C::NAME, args)', '<C: TypedCommand>', 'use seamone_core::ipc::TypedCommand;'
        for text in (call, bound, shared):
            self.assertEqual(approved.count(text), 1, text)
        for changed in (
            approved.replace(call, 'invoke(other::NAME, args)') + 'mod other { pub const NAME: &str = "get_library"; }',
            approved.replace(call, 'invoke(Raw::NAME, args)') + 'struct Raw; impl Raw { const NAME: &str = "get_library"; }',
            approved.replace(call, 'invoke(command::GetLibrary::NAME, args)') + 'mod command { pub struct GetLibrary; }',
            approved.replace(call, 'invoke({ let _ = C::NAME; other::NAME }, args)'),
            approved.replace(call, 'invoke(pick("get_library", C::NAME), args)'),
            approved.replace(call, 'invoke(<C as Named>::NAME, args)'),
            approved.replace(bound, '<C: Named>') + 'trait Named { const NAME: &str; }',
            approved.replace(shared, 'use crate::other::TypedCommand;'),
            approved.replace(shared, '') + 'trait TypedCommand { const NAME: &str; }',
            approved.replace(call, '{ struct C; impl C { const NAME: &str = "get_library"; } invoke(C::NAME, args) }'),
        ):
            with self.subTest(changed=changed):
                self.assertIn('accepts only a typed command NAME', '\n'.join(ui_bridge_errors(changed)))
        for changed in (
            approved.replace('pub(crate) async fn call_typed', '/// Calls one shared command\npub(crate) async fn call_typed'),
            approved.replace(call, 'invoke(<C as TypedCommand>::NAME, args)'),
            approved.replace(bound, "<C: Send + TypedCommand + 'static>"),
            approved.replace(bound, '<C>').replace('-> Result<C::Reply, String> {', '-> Result<C::Reply, String> where C: TypedCommand {'),
            approved.replace(shared, 'use seamone_core::ipc::{TypedCommand, command};').replace(call, 'invoke(command::GetLibrary::NAME, args)'),
            approved.replace(call, 'invoke(seamone_core::ipc::command::GetLibrary::NAME, args)'),
            approved.replace(shared, 'use seamone_core::ipc::{self, TypedCommand as Shared};').replace(bound, '<C: Shared>'),
        ):
            with self.subTest(changed=changed):
                self.assertNotEqual(changed, approved)
                self.assertEqual(list(ui_bridge_errors(changed)), [])

    def test_typed_bridge_checks_the_binding_under_every_extern_form(self):
        approved = (CHECK.parent.parent / 'app/ui/src/api/tauri.rs').read_text(encoding='utf-8')
        block, call = 'extern "C" {', 'invoke(C::NAME, args)'
        for text in (block, call):
            self.assertEqual(approved.count(text), 1, text)
        for form in ('extern {', 'unsafe extern {', 'unsafe extern "C" {', 'extern r"C" {', 'extern r#"C"# {', 'extern "system" {'):
            changed = approved.replace(block, form)
            with self.subTest(form=form):
                self.assertEqual(list(ui_bridge_errors(changed)), [])
                for original, bypass, reason in (
                    (call, 'invoke(other::NAME, args)', 'accepts only a typed command NAME'),
                    ('    async fn invoke', '    pub(crate) async fn invoke', 'must stay private'),
                ):
                    self.assertIn(reason, '\n'.join(ui_bridge_errors(changed.replace(original, bypass))))
        hidden = 'macro_rules! declare { ($abi:literal) => { ' + approved.replace(block, 'extern $abi {') + ' }; }'
        self.assertIn('direct Tauri access is forbidden', '\n'.join(ui_bridge_errors(hidden)))

    def test_typed_bridge_keeps_the_binding_private_and_accepts_ordinary_changes(self):
        approved = (CHECK.parent.parent / 'app/ui/src/api/tauri.rs').read_text(encoding='utf-8')
        self.assertEqual(list(ui_bridge_errors(approved)), [])
        self.assertEqual(list(ui_bridge_errors(approved + '\n// null means no reply\nfn is_empty(value: &JsValue) -> bool { value.is_null() }\n')), [])
        for original, bypass, reason in (
            ('    async fn invoke', '    pub(crate) async fn invoke', 'must stay private'),
            ('let value = invoke(', 'let raw = invoke;\n    let value = invoke(', 'accepts only a typed command NAME'),
            ('#[wasm_bindgen]\nextern', '#[wasm_bindgen(inline_js = "export function raw(n) { return window.__TAURI__.core.invoke(n); }")]\nextern',
             'direct Tauri access is forbidden'),
        ):
            with self.subTest(bypass=bypass):
                changed = approved.replace(original, bypass)
                self.assertNotEqual(changed, approved)
                self.assertIn(reason, '\n'.join(ui_bridge_errors(changed)))

    def test_inline_tauri_access_is_rejected_in_rust_and_trunk_html(self):
        source = self.root / 'ui-layer/src/lib.rs'
        source.write_text(
            '#[wasm_bindgen(inline_js = r#"export function raw() { return window.__TAURI_INTERNALS__.invoke; }"#)]',
            encoding='utf-8',
        )
        page = self.root / 'ui-layer/index.html'
        page.write_text(
            '<script>window.__TAURI__.core.invoke("get_library", {})</script>'
            '<button onclick="window.__TAURI_INTERNALS__.invoke()">invoke</button>',
            encoding='utf-8',
        )
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('src/lib.rs: 1: direct Tauri access is forbidden', result.stderr)
        self.assertEqual(result.stderr.count('index.html: direct Tauri access is forbidden'), 2)

    def test_rust_module_reuse_and_path_overrides_cannot_skip_the_scan(self):
        source = self.root / 'ui-layer/src/lib.rs'
        source.write_text(
            'include!("api/tauri.rs");\n'
            '#[path = "../outside.rs"] mod outside;\n'
            '#[cfg_attr(target_arch = "wasm32", path = "../wasm.rs")] mod other;\n'
            '#[r#path = "../outside.rs"] mod raw_path;\n'
            '#[r#cfg_attr(target_arch = "wasm32", r#path = "../wasm.rs")] mod raw_cfg_attr;\n'
            'use core::{include as read_source};\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('src/lib.rs: 1: UI source cannot use include!', result.stderr)
        self.assertIn('src/lib.rs: 2: UI source cannot override a module path', result.stderr)
        self.assertIn('src/lib.rs: 3: UI source cannot override a module path', result.stderr)
        self.assertIn('src/lib.rs: 4: UI source cannot override a module path', result.stderr)
        self.assertIn('src/lib.rs: 5: UI source cannot override a module path', result.stderr)
        self.assertIn('src/lib.rs: 6: UI source cannot use include!', result.stderr)

    def test_ui_product_targets_cannot_start_outside_the_scanned_source_directory(self):
        ui = self.root / 'ui-layer'
        (ui / 'other.rs').write_text('fn main() {}', encoding='utf-8')
        (ui / 'build.rs').write_text('fn main() {}', encoding='utf-8')
        self.add('ui-layer', '\n[[bin]]\nname="other"\npath="other.rs"\n')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('other.rs: UI product Rust targets must start under src', result.stderr)
        self.assertIn('build.rs: UI cannot generate Rust source', result.stderr)

    def test_inner_attributes_and_macro_variables_cannot_load_rust_outside_the_scan(self):
        source = self.root / 'ui-layer/src/lib.rs'
        source.write_text(
            'mod inline { #![path = ".."] mod outside; }\n'
            'mod configured { #![cfg_attr(all(), path = "..")] mod other; }\n'
            'macro_rules! call { ($m:ident) => { $m!("../outside.rs"); }; }\n'
            'macro_rules! attribute { ($a:meta) => { #[$a] mod outside; }; }\n'
            'macro_rules! inner { ($a:meta) => { mod inline { #![$a] mod outside; } }; }\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        for line in (1, 2):
            self.assertIn(f'src/lib.rs: {line}: UI source cannot override a module path', result.stderr)
        for line in (3, 4, 5):
            self.assertIn(f'src/lib.rs: {line}: UI macro variables cannot choose', result.stderr)
        source.write_text(
            'macro_rules! label { ($text:expr) => { $text }; }\n'
            'macro_rules! different { ($a:expr, $b:expr) => { $a != $b }; }\n'
            'fn different(include: u8, other: u8) -> bool { include != other }\n',
            encoding='utf-8',
        )
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_ui_source_module_cannot_point_to_an_unscanned_directory(self):
        ui = self.root / 'ui-layer'
        (ui / 'external').mkdir()
        (ui / 'src/linked').symlink_to('../external', target_is_directory=True)
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('src/linked: UI source must be stored under src without symlinks', result.stderr)

    def test_tauri_names_in_identifiers_and_escaped_strings_are_rejected(self):
        source = self.root / 'ui-layer/src/lib.rs'
        source.write_text(
            '\n'.join([
                '#[wasm_bindgen(js_namespace = __TAURI_INTERNALS__)]',
                r'let name = "\x5f_TAURI__";',
                'let button = r#"<button onclick="window.__TAURI__.core.invoke()">open</button>"#;',
            ]),
            encoding='utf-8',
        )
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stderr.count('direct Tauri access is forbidden'), 3)
        self.assertNotIn('UI media', result.stderr)

    def test_static_dom_literals_urls_and_embedded_documents_are_rejected(self):
        for source in ['document.create_element("audio")', 'document.create_element("video")',
                       'node.set_attribute("src", "data:audio/wav;base64,AAA")',
                       'format!("data:video/mp4;base64,{wav}")',
                       'let name = r#"audio"#;', r'let name = "\x61udio";',
                       'view! { <iframe/> }', 'view! { <embed/> }', 'view! { <object/> }']:
            with self.subTest(source=source):
                self.assertTrue(list(ui_output_errors(source)))
        self.assertEqual(list(ui_output_errors('let caption = "audio recording"; view! { <canvas/> }')), [])

    def test_trunk_html_is_checked_and_normal_html_still_passes(self):
        page = self.root / 'ui-layer/index.html'
        for markup in ['<audio autoplay></audio>', '<IFRAME src="song.wav"></IFRAME>',
                       '<embed src="data:audio/wav;base64,AAA"/>', '<object></object>',
                       '<a href="data:video/mp4;base64,AAA">open</a>', '<script>new Audio()</script>']:
            with self.subTest(markup=markup):
                self.assertTrue(ui_html_errors(markup))
                page.write_text(markup)
                result = self.check()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('index.html: UI media', result.stderr)
        page.write_text(self.approved_page, encoding='utf-8')
        self.assertEqual(self.check().returncode, 0)

    def test_trunk_config_cannot_change_the_entry_output_or_add_hooks(self):
        approved = self.trunk.read_text(encoding='utf-8')
        (self.ui / 'alternate.html').write_text('<link data-trunk rel="rust">', encoding='utf-8')
        variants = [
            approved.replace('index.html', 'alternate.html'),
            approved.replace('dist = "dist"', 'dist = "alternate"'),
            'dist = "alternate"\n' + approved,
            approved + '\n[[hooks]]\nstage = "pre_build"\ncommand = "replace-entry"\n',
        ]
        for config in variants:
            with self.subTest(config=config):
                self.trunk.write_text(config, encoding='utf-8')
                result = self.check()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('Trunk.toml: use the approved Trunk configuration', result.stderr)
        self.trunk.unlink()
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Trunk.toml: cannot read the approved Trunk configuration', result.stderr)

    def test_trunk_rust_link_must_use_its_checked_manifest_and_the_default_target(self):
        for markup in [
            self.approved_page.replace('rel="rust"', 'rel="rust" href="../asr-layer/Cargo.toml"'),
            self.approved_page.replace('rel="rust"', 'rel="rust" data-bin="other"'),
            self.approved_page.replace('<link data-trunk rel="rust" />', ''),
            self.approved_page + '<link data-trunk rel="rust">',
            '<!--> <link data-trunk rel="rust" href="../other/Cargo.toml"> --><!-- -- >'
            '<link data-trunk rel="rust"> -->',
        ]:
            with self.subTest(markup=markup):
                self.page.write_text(markup, encoding='utf-8')
                result = self.check()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('index.html: ', result.stderr)
                self.assertTrue(list(trunk_entry_errors(markup)))

    def test_trunk_product_html_can_load_css_but_cannot_add_a_script_pipeline(self):
        self.page.write_text(self.approved_page.replace(
            '<title>', '<!-- shown before the app starts -->\n    <link data-trunk rel="icon" href="icon.png" />\n    <title>',
        ), encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.page.write_text(
            self.approved_page + '<link data-trunk rel="copy-file" href="other.js"><script src="other.js"></script>',
            encoding='utf-8',
        )
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('the Trunk entry cannot load JavaScript', result.stderr)
        inline = self.approved_page + '<link data-trunk rel="inline" href="other.js">'
        self.assertIn('cannot load JavaScript', '\n'.join(trunk_entry_errors(inline)))

    def test_tauri_build_directory_and_overlay_must_use_the_checked_trunk_project(self):
        overlay = self.tauri.with_name('tauri.whisper-macos.conf.json')
        overlay.write_text('{"bundle":{"macOS":{"minimumSystemVersion":"11.0"}}}', encoding='utf-8')
        approved = self.tauri.read_text(encoding='utf-8')
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
        for config in [
            approved.replace('trunk build --release', 'trunk build alternate.html'),
            approved.replace('../ui-layer', '../asr-layer'),
            approved.replace('../ui-layer/dist', '../asr-layer/dist'),
        ]:
            with self.subTest(config=config):
                self.tauri.write_text(config, encoding='utf-8')
                result = self.check()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('Tauri build and dev must use Trunk and the checked UI directory', result.stderr)
        self.tauri.write_text(approved, encoding='utf-8')
        overlay.write_text('{"build":{"frontendDist":"../other/dist"}}', encoding='utf-8')
        self.tauri.with_name('Tauri.macos.conf.json').write_text('{"build":{"frontendDist":"../other/dist"}}')
        self.tauri.with_name('tauri.windows.toml').write_text('[build]\nfrontendDist = "elsewhere"')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Tauri overlays cannot change the checked frontend build configuration', result.stderr)
        self.assertIn('Tauri.macos.conf.json: Tauri overlays cannot change', result.stderr)
        self.assertIn('tauri.windows.toml: use the approved JSON Tauri configuration format', result.stderr)

    def test_checked_host_must_be_the_project_used_by_the_release_commands(self):
        workspace = self.root / 'Cargo.toml'
        workspace.write_text(workspace.read_text().replace('app/src-tauri', 'another/host'))
        self.crate('another/host', 'seamone')
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('the checked Tauri host must be app/src-tauri', result.stderr)


if __name__ == "__main__":
    unittest.main()
