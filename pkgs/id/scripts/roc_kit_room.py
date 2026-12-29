"""Export a self-contained live Worker without account data or deployment."""
import re
import secrets
import shutil
import subprocess
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED


def replace_once(source, before, after):
    if source.count(before) != 1:
        raise ValueError(f"expected one live adapter binding for {before!r}")
    return source.replace(before, after)


def room_archive(root, web, wasm, offline):
    """Use the same guest, browser adapters, relay pin and room as Launchpad."""
    explorer = root.parent / "id-explorer"
    shared = root / "examples/roc-web-wasm/web"
    template = root / "examples/roc-kit-live/room"
    if not (explorer / "stage-iroh.mjs").is_file():
        raise ValueError("room requires the sibling pkgs/id-explorer checkout.")
    if not (explorer / "node_modules/esbuild").is_dir() or not shutil.which("node"):
        raise ValueError("room needs Node and the id-explorer dependencies. Run npm install in pkgs/id-explorer.")
    # Use the actual guest's public ID even if the project directory was renamed.
    inspect = """
import { readFileSync } from "node:fs";
import { WebWasmApp } from "./runtime.mjs";
const guest = await WebWasmApp.instantiate(readFileSync(process.argv[1]));
const id = guest.records()?.app_id;
if (typeof id !== "string") throw Error("Missing live app_id");
process.stdout.write(id);
"""
    app_id = subprocess.run(["node", "--input-type=module", "-e", inspect, str(wasm)],
                            stdout=subprocess.PIPE, text=True, cwd=shared, check=True).stdout
    if not re.fullmatch(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*", app_id) or len(app_id) > 55:
        raise ValueError("room requires a lower-kebab-case app_id of at most 55 characters.")
    def read(path):
        return path.read_text(encoding="utf-8")

    html = replace_once(read(web / "index.html"), "<body>", "<body data-live-cloud>")
    html = replace_once(html, 'href="/try/store/" id="home">Launchpad</a>',
                        'href="./solo.download" id="home">Download</a>')
    server = replace_once(read(explorer / "src/live-room.mjs"),
                          '"../../id/examples/roc-web-wasm/web/runtime.mjs"', '"./public/try/runtime.mjs"')
    server = replace_once(server, '"../live/session.mjs"', '"./public/try/live/session.mjs"')
    files = {
        "live-room.mjs": server,
        "public/try/runtime.mjs": read(shared / "runtime.mjs"),
        "public/try/live/run-replay.mjs": read(shared / "run-replay.mjs"),
        "public/try/live/session.mjs": read(shared / "live-session.mjs"),
        "public/try/live/controls.mjs": read(shared / "live-controls.mjs"),
        "public/try/live/index.html": html,
        "public/try/live/solo.download": offline,
        "public/try/live/game.wasm": wasm.read_bytes(),
        "public/try/player/club/peers.mjs": read(explorer / "player/club/peers.mjs"),
        "README.md": read(template / "README.md"),
    }
    for name in ("worker.mjs", "wrangler.jsonc"):
        files[name] = replace_once(read(template / name), "__KIT_APP_ID__", app_id)
    files["public/try/live/live.mjs"] = replace_once(read(web / "live.mjs"), '"./driftline.wasm"', '"./game.wasm"')
    for name in ("live.css", "river.mjs"):
        files["public/try/live/" + name] = read(web / name)
    # Stage the existing digest-verified Iroh loader. Only named assets enter
    # the archive, even if the source tree contains a local Wrangler state.
    stage = explorer / ("starter-stage." + secrets.token_hex(10))
    stage.mkdir()
    try:
        club = stage / "try/player/club"
        club.mkdir(parents=True)
        subprocess.run(["node", "stage-iroh.mjs", f"./{stage.name}/try"], cwd=explorer, check=True)
        for name in ("iroh-worker.mjs", "iroh-relays.mjs", "iroh-web.mjs", "iroh-web.wasm", "iroh-notices.txt"):
            files["public/try/player/club/" + name] = (club / name).read_bytes()
    finally:
        shutil.rmtree(stage)
    archive = wasm.with_suffix(".zip")
    with ZipFile(archive, "x") as out:
        for name, data in sorted(files.items()):
            info = ZipInfo(name)
            info.external_attr = 0o100644 << 16
            out.writestr(info, data, compress_type=ZIP_DEFLATED)
    return archive
