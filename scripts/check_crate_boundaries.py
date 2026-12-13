"""Check Cargo dependencies and the host and UI boundaries."""

import json
import re
import subprocess
import sys
from hashlib import sha256
from pathlib import Path
from html.parser import HTMLParser

from rust_tokens import enclosing_attribute, module_path_attribute, tokens
from check_review_writes import string_value
from ui_entry import UI_DIST, UI_INDEX, tauri_config_errors, trunk_config_errors


WORKSPACE_IMPORTS = {
    "seamone-core": set(),
    "seamone-fl-contract": set(),
    "seamone-client": {"seamone-fl-contract"},
    "seamone-server": {"seamone-fl-contract"},
    "seamone-ui": {"seamone-core"},
    "seamone-asr": {"seamone-core"},
    "seamone-runtime": {"seamone-core", "seamone-asr"},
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
UI_IPC_BRIDGE_SHA256 = 'f484204e2d81966ce4401b410eff59e275b7645ecd0b883a53724d8d2e1b6744'
UI_INDEX_SHA256 = 'cb87df0a7f29b8076b44d0fe6401f89c36b56781847eaa2777928c7f16753e12'
TAURI_IPC_GLOBAL = re.compile(r'\b(?:__TAURI__|__TAURI_INTERNALS__)\b')
UI_IPC_ERROR = 'direct Tauri access is forbidden; use crate::api::call_typed and seamone_core::ipc::command'
HOST_IPC_ADAPTER = Path('src/ipc.rs')
HOST_IPC_SHA256 = 'dc22bad889d1669a6f07a85028135ab5ed5a849ec2fd6cbea439bc470cbee175'
HOST_BUILD_SHA256 = '1505501b65e326516facb2b8b76e86906a2385ec20994957b4a16979a2e95283'
HOST_REGISTRATION_NAMES = {'invoke_handler', 'generate_handler', 'extend_api'}
HOST_IPC_ERROR = 'Tauri command registration belongs in src/ipc.rs; add commands to the shared IPC catalog'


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


def ui_ipc_errors(path, source):
    if path == UI_IPC_BRIDGE:
        if sha256(source.encode('utf-8')).hexdigest() != UI_IPC_BRIDGE_SHA256:
            yield 'the private Tauri bridge changed; preserve call_typed and review the binding with the boundary check'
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
        if error is not None:
            line = source.count('\n', 0, token.start) + 1
            yield f'{line}: {error}'


def host_checked_file_errors(path, digest, description, guidance):
    if path.is_symlink() or not path.is_file():
        yield f'{path}: the checked host {description} must be a regular file'
    elif sha256(path.read_text(encoding='utf-8').encode('utf-8')).hexdigest() != digest:
        yield f'{path}: the checked host {description} changed; {guidance}'


def host_source_errors(root, targets):
    source_dir = root / 'src'
    if source_dir.is_symlink() or not source_dir.is_dir():
        yield f'{source_dir}: host source must be stored under src without symlinks'
        return
    adapter = root / HOST_IPC_ADAPTER
    yield from host_checked_file_errors(
        adapter, HOST_IPC_SHA256, 'IPC adapter', 'preserve registration through the shared IPC catalog',
    )
    build_script = root / 'build.rs'
    yield from host_checked_file_errors(
        build_script, HOST_BUILD_SHA256, 'build script', 'review its Cargo and command permission setup',
    )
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
        if sha256(source.encode('utf-8')).hexdigest() != UI_INDEX_SHA256:
            yield f'{html}: the checked Trunk entry changed; review its Rust link to the adjacent Cargo.toml'
        for error in ui_html_errors(source):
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
