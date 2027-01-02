"""Build from a kit project with the pinned compiler, using the existing ID hosts."""
import base64
from contextlib import ExitStack, contextmanager
import os
import json
import re
from pathlib import Path
import shutil
import subprocess
import tempfile

from roc_wasm_provenance import HEX256, compiler_identity, digest, unique_fields


def data_module(content):
    return "data:text/javascript;base64," + base64.b64encode(content.encode()).decode()


def live_page(root, web, wasm):
    """Inline the renderer, simulation and input adapter for offline solo play."""
    shared = root / "examples/roc-web-wasm/web"
    script = (web / "live.mjs").read_text(encoding="utf-8")
    page = (web / "index.html").read_text(encoding="utf-8")
    css = (web / "live.css").read_text(encoding="utf-8")
    for specifier, module in {
        "../runtime.mjs": shared / "runtime.mjs",
        "./session.mjs": shared / "live-session.mjs",
        "./controls.mjs": shared / "live-controls.mjs",
        "./river.mjs": web / "river.mjs",
    }.items():
        source = module.read_text(encoding="utf-8")
        if specifier == "./session.mjs":
            replay = (shared / "run-replay.mjs").read_text(encoding="utf-8")
            source = source.replace('"./run-replay.mjs"', f'"{data_module(replay)}"')
        script = script.replace(f'"{specifier}"', f'"{data_module(source)}"')
    if 'const embedded = "";' not in script:
        raise ValueError("live.mjs is missing the embedded Wasm binding")
    script = script.replace('const embedded = "";',
                            'const embedded = "' + base64.b64encode(wasm.read_bytes()).decode() + '";')
    policy = """<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src data: 'wasm-unsafe-eval'; style-src 'unsafe-inline'">"""
    # Accept both the original starter and Prettier's self-closing link.
    # Normalize before counting so mixed duplicates are still rejected.
    stylesheet = '<link rel="stylesheet" href="./live.css">'
    page = re.sub(r'<link\s+rel="stylesheet"\s+href="\./live\.css"\s*/?>', stylesheet, page)
    for key, value in {
        stylesheet: policy + "<style>" + css + "</style>",
        '<script type="module" src="./live.mjs"></script>': f'<script type="module" src="{data_module(script)}"></script>',
    }.items():
        if page.count(key) != 1:
            raise ValueError("live HTML is missing a required binding: " + key)
        page = page.replace(key, value)
    return page


def standalone(root, wasm):
    """Inline closed ES modules so the local page needs no server or network."""
    modules = root / "examples/roc-web-wasm/web"
    runtime = data_module((modules / "runtime.mjs").read_text(encoding="utf-8"))
    renderer = (modules / "renderer.mjs").read_text(encoding="utf-8")
    if renderer.count('"./runtime.mjs"') != 1:
        raise ValueError("renderer imports changed. Update the offline module bindings.")
    renderer = data_module(renderer.replace('"./runtime.mjs"', f'"{runtime}"'))
    # A standalone checkout of pkgs/id still has the direct command interface.
    tools = root.parent / "id-explorer/starter/tools.mjs"
    definitions = tools.read_text(encoding="utf-8") if tools.is_file() else "export const tools=[];"
    html = (root / "scripts/roc-kit-web.html").read_text(encoding="utf-8")
    for key, value in {
        "@@RUNTIME@@": runtime,
        "@@RENDERER@@": renderer,
        "@@TOOLS@@": data_module(definitions),
        "@@WASM@@": base64.b64encode(wasm.read_bytes()).decode(),
    }.items():
        if html.count(key) != 1:
            raise ValueError(f"missing or repeated template binding {key}")
        html = html.replace(key, value)
    return html


def output_path(app, target, args, hosts):
    adapter = "web" if target == "room" else target
    core, entry = app / "core/main.roc", app / adapter / "main.roc"
    if target == "room" and not (entry.parent / "live.mjs").is_file():
        raise ValueError("room requires a live web adapter. Create an app with new NAME --template live.")
    if not core.is_file() or not entry.is_file():
        available = [name for name in hosts if (app / name / "main.roc").is_file()]
        options = ", ".join(available) or "none"
        raise ValueError(f"expected core/main.roc and {adapter}/main.roc in {app}. Available hosts: {options}")
    suffix = {"web": ".html", "program": ".wasm", "stdio": "", "room": "-room.zip"}[target]
    if args.target == "all" or not args.output:
        dest = (args.output or app / "dist") / (app.name + suffix)
    else:
        dest = args.output
    if not args.output and dest.parent.is_symlink():
        raise ValueError("the default output directory is a link. Choose an explicit --output.")
    if os.path.lexists(dest):
        if dest.is_symlink() or not dest.is_file():
            raise ValueError(f"output must be a regular file: {dest}")
        if not args.replace:
            raise ValueError(f"{dest} already exists. Use --replace to rebuild or choose --output.")
    if args.output and not dest.parent.is_dir():
        raise ValueError(f"output directory does not exist: {dest.parent}")
    if dest.suffix == ".roc" or dest.resolve() in (entry.resolve(), core.resolve()) or (
            adapter == "web" and dest.resolve().parent == entry.parent.resolve() and
            dest.suffix in (".mjs", ".css", ".html")):
        raise ValueError("choose an output outside the Roc source files")
    return dest


@contextmanager
def publication_lock(directory):
    """Keep concurrent kit builds from interleaving replacements or rollbacks."""
    if os.name != "posix":
        yield
        return
    import fcntl
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


def publish(directory, staged, replace):
    # Never swap the whole directory. Keep the old inodes until the last
    # destination succeeds, even if another process creates a file mid-build.
    with publication_lock(directory), ExitStack() as rollback:
        for artifact, dest in staged:
            if replace and os.path.lexists(dest):
                if dest.is_symlink() or not dest.is_file():
                    raise ValueError(f"output must be a regular file: {dest}")
                if len(staged) > 1:
                    backup = artifact.with_name(artifact.name + ".previous")
                    os.link(dest, backup)
                    rollback.callback(backup.replace, dest)
                artifact.replace(dest)
            else:
                os.link(artifact, dest)
                rollback.callback(dest.unlink)
        rollback.pop_all()


def build(root, args, hosts):
    app = args.project.resolve(strict=True)
    targets = list(hosts) if args.target == "all" else [args.target]
    if args.target == "all" and args.output and (args.output.is_symlink() or not args.output.is_dir()):
        raise ValueError("--target all requires an existing output directory, not a link or file")
    outputs = {target: output_path(app, target, args, hosts) for target in targets}
    receipts = {target: dest.with_name(dest.name + ".provenance.json")
                for target, dest in outputs.items()}
    for receipt in receipts.values():
        if os.path.lexists(receipt):
            if receipt.is_symlink() or not receipt.is_file():
                raise ValueError(f"provenance output must be a regular file: {receipt}")
            if not args.replace:
                raise ValueError(f"{receipt} already exists. Use --replace to rebuild or choose --output.")
    if getattr(args, "dry_run", False):
        for target, dest in outputs.items():
            print(f"[dry-run] would build {target} at {dest.absolute()}")
            print(f"[dry-run] would record provenance at {receipts[target].absolute()}")
        return
    roc = shutil.which(os.environ.get("ROC", "roc"))
    tag = (root / "nix/roc-version").read_text().strip()
    if not roc:
        raise ValueError(f"Roc {tag} is missing. Build in the pinned ID environment or set ROC.")
    roc = str(Path(roc).absolute())
    identity = compiler_identity(Path(roc), tag)
    core = app / "core/main.roc"
    core_digest = digest(core)
    zig = shutil.which(os.environ.get("ZIG", "zig"))
    if not zig:
        raise ValueError("Zig is missing. Use the ID toolchain or set ZIG.")
    subprocess.run([roc, "test", "core/main.roc"], cwd=app, check=True)
    directory = outputs[targets[0]].parent
    if not args.output:
        directory.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        staged = []
        checked_sources = {core: core_digest}
        for target, dest in outputs.items():
            adapter = "web" if target == "room" else target
            source = app / adapter
            entry = source / "main.roc"
            entry_digest = digest(entry)
            checked_sources[entry] = entry_digest
            subprocess.run(["bash", "build-host.sh"], cwd=root / "examples" / hosts[adapter],
                           env=dict(os.environ, ZIG=str(Path(zig).absolute())), check=True)
            artifact = Path(tmp).absolute() / ("native" if adapter == "stdio" else f"{adapter}.wasm")
            flags = ["--target=x64musl", "--no-cache"] if adapter == "stdio" else ["--target=wasm32", "--wasm-memory=8454144"]
            subprocess.run([roc, "build", "main.roc", *flags, f"--output={artifact}"],
                           cwd=source, check=True)
            guest_digest = digest(artifact)
            if target == "room":
                from roc_kit_room import room_archive
                artifact = room_archive(root, source, artifact, live_page(root, source, artifact))
            elif target == "web":
                html = (live_page(root, source, artifact) if (source / "live.mjs").is_file()
                        else standalone(root, artifact))
                artifact = artifact.with_suffix(".html")
                artifact.write_text(html, encoding="utf-8")
            staged.append((artifact, dest))
            receipt = Path(tmp) / f"{target}.provenance.json"
            record = {
                "schema": "id.roc.kit-build/v1",
                "target": target,
                "compiler": identity,
                "source": {"entry": f"{adapter}/main.roc", "sha256": entry_digest,
                           "coreSha256": core_digest},
                "guestSha256": guest_digest,
                "artifact": {"name": dest.name, "sha256": digest(artifact)},
            }
            receipt.write_text(json.dumps(record, sort_keys=True, indent=2) + "\n", encoding="utf-8")
            staged.append((receipt, receipts[target]))
        if digest(Path(roc)) != identity["entrypoint_sha256"]:
            raise ValueError("Roc compiler entrypoint changed during kit build")
        if any(digest(path) != expected for path, expected in checked_sources.items()):
            raise ValueError("Roc source entry changed during kit build")
        publish(directory, staged, args.replace)
    for target, dest in outputs.items():
        print(f"Built {target} at {dest.absolute()}")
        print(f"Provenance: {receipts[target].absolute()}")


def check_build(root, args):
    """Validate a local kit receipt against selected bytes; do not run them."""
    artifact = args.artifact
    receipt = artifact.with_name(artifact.name + ".provenance.json")
    if artifact.is_symlink() or not artifact.is_file():
        raise ValueError("kit artifact must be a regular file")
    if receipt.is_symlink() or not receipt.is_file() or receipt.stat().st_size > 8192:
        raise ValueError("kit provenance receipt must be a small regular file")
    record = json.loads(receipt.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
    if not isinstance(record, dict) or set(record) != {
        "schema", "target", "compiler", "source", "guestSha256", "artifact"
    } or record["schema"] != "id.roc.kit-build/v1":
        raise ValueError("unsupported kit provenance receipt")
    target = record["target"]
    if target not in ("web", "stdio", "program", "room") or (args.target and args.target != target):
        raise ValueError("kit provenance target mismatch")
    adapter = "web" if target == "room" else target

    def hash_value(value):
        return isinstance(value, str) and HEX256.fullmatch(value) is not None

    compiler = record["compiler"]
    source = record["source"]
    final = record["artifact"]
    if (not isinstance(compiler, dict) or set(compiler) != {"version", "entrypoint_sha256"}
            or not isinstance(compiler["version"], str)
            or not hash_value(compiler["entrypoint_sha256"])
            or not isinstance(source, dict) or set(source) != {"entry", "sha256", "coreSha256"}
            or source["entry"] != f"{adapter}/main.roc"
            or not hash_value(source["sha256"]) or not hash_value(source["coreSha256"])
            or not isinstance(final, dict) or set(final) != {"name", "sha256"}
            or final["name"] != artifact.name or not hash_value(final["sha256"])
            or not hash_value(record["guestSha256"])):
        raise ValueError("invalid kit provenance fields")
    if digest(artifact) != final["sha256"]:
        raise ValueError("kit artifact digest mismatch")
    if target in ("stdio", "program") and record["guestSha256"] != final["sha256"]:
        raise ValueError("kit guest digest mismatch")
    app = args.project.resolve(strict=True)
    if (digest(app / adapter / "main.roc") != source["sha256"]
            or digest(app / "core/main.roc") != source["coreSha256"]):
        raise ValueError("kit source entry digest mismatch")
    pin = (root / "nix/roc-version").read_text().strip()
    if compiler["version"] != pin:
        raise ValueError("kit compiler version pin mismatch")
    roc = shutil.which(os.environ.get("ROC", "roc"))
    if not roc:
        raise ValueError("pinned Roc compiler is missing")
    if compiler_identity(Path(roc).absolute(), pin) != compiler:
        raise ValueError("kit compiler entrypoint digest mismatch")
    print(f"Verified kit {target} provenance: {artifact.absolute()}")
