"""Build from a kit project with the pinned compiler, using the existing ID hosts."""
import base64
from contextlib import ExitStack, contextmanager
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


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
    # Formatters write the stylesheet link either as <link ...> or <link ... />.
    stylesheet = [key for key in ('<link rel="stylesheet" href="./live.css">',
                                  '<link rel="stylesheet" href="./live.css" />') if key in page]
    for key, value in {
        stylesheet[0] if len(stylesheet) == 1 else '<link rel="stylesheet" href="./live.css">':
            policy + "<style>" + css + "</style>",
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
    if getattr(args, "dry_run", False):
        for target, dest in outputs.items():
            print(f"[dry-run] would build {target} at {dest.absolute()}")
        return
    roc = shutil.which(os.environ.get("ROC", "roc"))
    tag = (root / "nix/roc-version").read_text().strip()
    if not roc:
        raise ValueError(f"Roc {tag} is missing. Build in the pinned ID environment or set ROC.")
    roc = str(Path(roc).absolute())
    actual = subprocess.run([roc, "version"], text=True, capture_output=True, check=True).stdout.strip()
    if actual != f"Roc compiler version {tag}":
        raise ValueError(f"expected Roc {tag}, got {actual!r}. Check ROC or the ID environment.")
    zig = shutil.which(os.environ.get("ZIG", "zig"))
    if not zig:
        raise ValueError("Zig is missing. Use the ID toolchain or set ZIG.")
    subprocess.run([roc, "test", "core/main.roc"], cwd=app, check=True)
    directory = outputs[targets[0]].parent
    if not args.output:
        directory.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        staged = []
        for target, dest in outputs.items():
            adapter = "web" if target == "room" else target
            source = app / adapter
            subprocess.run(["bash", "build-host.sh"], cwd=root / "examples" / hosts[adapter],
                           env=dict(os.environ, ZIG=str(Path(zig).absolute())), check=True)
            artifact = Path(tmp).absolute() / ("native" if adapter == "stdio" else f"{adapter}.wasm")
            flags = ["--target=x64musl"] if adapter == "stdio" else ["--target=wasm32", "--wasm-memory=8454144"]
            subprocess.run([roc, "build", "main.roc", *flags, f"--output={artifact}"],
                           cwd=source, check=True)
            if target == "room":
                from roc_kit_room import room_archive
                artifact = room_archive(root, source, artifact, live_page(root, source, artifact))
            elif target == "web":
                html = (live_page(root, source, artifact) if (source / "live.mjs").is_file()
                        else standalone(root, artifact))
                artifact = artifact.with_suffix(".html")
                artifact.write_text(html, encoding="utf-8")
            staged.append((artifact, dest))
        publish(directory, staged, args.replace)
    for target, dest in outputs.items():
        print(f"Built {target} at {dest.absolute()}")
