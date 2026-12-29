#!/usr/bin/env python3
"""Index Kenney packs and import one release into an ID asset directory.

Operator argument contract #3352: declare every option and positional, reject
abbreviations and unknowns, validate before any network or filesystem I/O.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import posixpath
import re
import stat
import struct
import sys
import tempfile
import time
from html.parser import HTMLParser
from urllib.parse import unquote, urljoin, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener
import xml.etree.ElementTree as ET
import zipfile

INDEX = "https://kenney.nl/assets"
CATALOG = Path(__file__).with_name("catalog.json")
SLUG = r"[a-z0-9]+(?:-[a-z0-9]+)*"
MIB = 1024 * 1024
MAX_ARCHIVE = 256 * MIB
MAX_FILES = 20_000
MAX_TOTAL = 1024 * MIB
MAX_FILE = 128 * MIB
MAX_FRAMES = 100_000


def official(url):
    p = urlsplit(url)
    if p.scheme != "https" or p.netloc not in {"kenney.nl", "www.kenney.nl"}:
        raise ValueError(f"expected an official Kenney URL, got {url!r}")
    return p


class OfficialRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        official(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download(url, limit=4 * MIB):
    official(url)
    req = Request(url, headers={"User-Agent": "ID-Asset-Catalog/1.0 (+https://github.com/developing-today/code)"})
    with build_opener(OfficialRedirect()).open(req, timeout=45) as stream:
        body = stream.read(limit + 1)
    if len(body) > limit:
        raise ValueError(f"{url} exceeds {limit} bytes")
    return body


class Links(HTMLParser):
    """Read links from the official listing, including image + title duplicates."""

    def __init__(self, html):
        super().__init__()
        self.links = []
        self.href = None
        self.cc0 = False
        self.feed(html)
        self.close()

    def handle_starttag(self, tag, attrs):
        if tag != "a":
            return
        self.href = urljoin(INDEX + "/", dict(attrs).get("href") or "")
        self.label = []
        url = urlsplit(self.href)
        if url.hostname in {"creativecommons.org", "www.creativecommons.org"}:
            self.cc0 |= url.path.startswith("/publicdomain/zero/1.0")

    def handle_data(self, data):
        if data.strip().lower() in {"cc0 license", "creative commons cc0"}:
            self.cc0 = True
        if self.href:
            self.label.append(data)

    def handle_endtag(self, tag):
        if tag == "a" and self.href:
            p = urlsplit(self.href)
            if p.scheme == "https" and p.netloc in {"kenney.nl", "www.kenney.nl"}:
                self.links.append((self.href, " ".join("".join(self.label).split())))
            self.href = None


def discover(get=download, pause=time.sleep):
    page, last, packs = 1, 1, {}
    while page <= last:
        if page > 1:
            pause(1)
        url = INDEX if page == 1 else f"{INDEX}/page:{page}"
        before = len(packs)
        for href, label in Links(get(url).decode()).links:
            path = unquote(urlsplit(href).path).rstrip("/")
            link = re.fullmatch(r"/assets/page:(\d+)", path)
            if link:
                last = max(last, int(link[1]))
                if last > 500:
                    raise ValueError("unexpected pagination")
            match = re.fullmatch(rf"/assets/({SLUG})", path)
            if match and match[1] != "upcoming":
                slug = match[1]
                if slug not in packs or label:
                    packs[slug] = {"slug": slug, "title": label or slug, "url": f"{INDEX}/{slug}"}
        if len(packs) == before:
            raise ValueError(f"missing or repeated packs on {url}")
        page += 1
    return {"source": INDEX, "packs": [packs[k] for k in sorted(packs)]}


def release(slug, get=download):
    html = get(f"{INDEX}/{slug}").decode()
    page = Links(html)
    if not page.cc0:
        raise ValueError("page does not indicate CC0")
    links = {u for u, _ in page.links if re.fullmatch(
        rf"/media/pages/assets/{re.escape(slug)}/[\w.-]+/[\w.%+-]+\.zip", urlsplit(u).path, re.I)}
    if len(links) != 1:
        raise ValueError("expected one official ZIP download, use import for a local copy")
    return links.pop()


def normalize(name):
    if not name or len(name) > 1024 or re.search(r"[\x00-\x1f\\:]", name):
        raise ValueError(f"invalid archive path {name!r}")
    parts = name.split("/")
    if any(p in {"", ".", ".."} for p in parts):
        raise ValueError(f"invalid archive path {name!r}")
    return "/".join(re.sub("[^a-z0-9_.-]+", "-", p.lower()) for p in parts)


def describe(name, raw):
    ext = PurePosixPath(name).suffix.lower()
    if ext == ".png" and raw[:8] == b"\x89PNG\r\n\x1a\n" and raw[12:16] == b"IHDR" and len(raw) >= 24:
        w, h = struct.unpack(">II", raw[16:24])
        if not w or not h or w > 65536 or h > 65536:
            raise ValueError(f"invalid PNG dimensions on {name}")
        return {"kind": "image", "width": w, "height": h}, ext
    for kind, extensions in (
        ("image", ".jpg .jpeg .bmp .webp .gif .avif"),
        ("audio", ".ogg .wav .mp3 .flac .m4a"),
        ("model", ".glb .gltf .fbx .obj .dae .blend .vox .stl"),
        ("vector", ".svg .eps .ai"),
        ("font", ".ttf .otf .woff .woff2"),
        ("metadata", ".json .xml .tsx .tmx .atlas .txt .csv .mtl"),
    ):
        if ext in extensions.split():
            return {"kind": kind}, ext if kind in {"image", "audio"} else ".bin"
    return {"kind": "file"}, ".bin"


def make_grid(sheet, tile_width, tile_height, spacing=0, margin=0, count=None):
    if min(tile_width, tile_height) <= 0 or min(spacing, margin) < 0:
        raise ValueError("invalid grid geometry")
    columns = (sheet["width"] - 2 * margin + spacing) // (tile_width + spacing)
    rows = (sheet["height"] - 2 * margin + spacing) // (tile_height + spacing)
    if min(columns, rows) <= 0 or columns * rows > MAX_FRAMES:
        raise ValueError(f"invalid grid size on {sheet['source']}")
    if count is None:
        count = columns * rows
    if not 1 <= count <= columns * rows:
        raise ValueError("grid tile count out of range")
    sheet["grid"] = dict(tileWidth=tile_width, tileHeight=tile_height, columns=columns,
                         rows=rows, spacing=spacing, margin=margin)
    sheet["frames"] = [
        dict(name=str(i), x=margin + i % columns * (tile_width + spacing),
             y=margin + i // columns * (tile_height + spacing), w=tile_width, h=tile_height)
        for i in range(count)
    ]


def attach_sheet(path, raw, sheets):
    """Read common Kenney TextureAtlas XML and single-image Tiled TSX sidecars."""
    src = raw.decode("utf-8-sig")
    if re.search("<!(?:DOCTYPE|ENTITY)", src, re.I):
        raise ValueError("unsupported document type")
    root = ET.fromstring(src)
    if root.tag == "TextureAtlas":
        image = root.get("imagePath", str(PurePosixPath(path).with_suffix(".png").name))
    elif root.tag == "tileset" and root.find("image") is not None:
        image = root.find("image").attrib["source"]
    else:
        return
    # Resolve only against the in-memory manifest, never against a local path.
    key = posixpath.normpath(posixpath.join(posixpath.dirname(path), image.replace("\\", "/")))
    sheet = sheets[key.casefold()]
    if "frames" in sheet:
        raise ValueError("conflicting descriptors")
    if root.tag == "tileset":
        count = root.get("tilecount")
        make_grid(sheet, int(root.attrib["tilewidth"]), int(root.attrib["tileheight"]),
                  int(root.get("spacing", 0)), int(root.get("margin", 0)), int(count) if count else None)
        return len(sheet["frames"])
    frames, names = [], set()
    for node in root.iterfind("SubTexture"):
        label = node.attrib["name"]
        x, y, w, h = (int(node.attrib[k]) for k in ("x", "y", "width", "height"))
        if (not label or label in names or len(frames) >= MAX_FRAMES or
                min(x, y) < 0 or min(w, h) <= 0 or
                x + w > sheet["width"] or y + h > sheet["height"] or
                node.get("rotated", "false").lower() not in ("false", "0")):
            raise ValueError(f"invalid, rotated, or duplicate frame {label!r}")
        frames.append(dict(name=label, x=x, y=y, w=w, h=h))
        names.add(label)
    if frames:
        sheet["frames"] = frames
    return len(frames)


def write_json(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def kenney_grid(text, sheet):
    """Recognize Kenney's Tilesheet.txt only if the complete grid matches the PNG."""
    size = re.search(r"tile size[^\d\n]*(\d{1,5})px\s*[x×]\s*(\d{1,5})px", text, re.I)
    columns = re.search(r"\(horizontal\)[^\d\n]*(\d{1,5})", text, re.I)
    rows = re.search(r"\(vertical\)[^\d\n]*(\d{1,5})", text, re.I)
    path = sheet["source"].lower()
    if not (size and columns and rows and re.search(r"(^|/)(tilemap|tilesheet)(_packed)?\.png$", path)):
        return 0
    w, h = int(size[1]), int(size[2])
    cols, rows = int(columns[1]), int(rows[1])
    gap = re.search(r"space between tiles[^\d\n]*(\d{1,5})px", text, re.I)
    spacing = 0 if path.endswith("_packed.png") or not gap else int(gap[1])
    if min(w, h, cols, rows) < 1 or (sheet["width"], sheet["height"]) != (
            w * cols + spacing * (cols - 1), h * rows + spacing * (rows - 1)):
        return 0
    make_grid(sheet, w, h, spacing)
    return len(sheet["frames"])


def unpack(archive, out, slug, grids):
    assets, names, sheets, metadata, warnings = [], set(), {}, [], []
    total = 0
    (out / "blob").mkdir()
    if not 0 < len(archive.infolist()) <= MAX_FILES:
        raise ValueError("invalid member count")
    for z in sorted(archive.infolist(), key=lambda z: z.orig_filename):
        path = z.orig_filename
        if stat.S_IFMT(z.external_attr >> 16) not in (0, stat.S_IFREG, stat.S_IFDIR) or z.flag_bits & 1:
            raise ValueError(f"unsupported member {path!r}")
        if z.is_dir():
            normalize(path[:-1])
            continue
        key = normalize(path)
        if key in names:
            raise ValueError(f"duplicate or ambiguous asset path {path!r}")
        names.add(key)
        total += z.file_size
        if z.file_size > MAX_FILE or total > MAX_TOTAL:
            raise ValueError("unpacked size limit exceeded")
        raw = archive.read(z)
        digest = hashlib.sha256(raw).hexdigest()
        attrs, ext = describe(path, raw)
        blob = f"blob/{digest}{ext}"
        if not (out / blob).exists():
            (out / blob).write_bytes(raw)
        asset = dict(name=f"kenney/{slug}/{key}", source=path, path=blob, sha256=digest, **attrs)
        assets.append(asset)
        if "width" in asset:
            sheets[path.casefold()] = asset
        elif key.endswith((".xml", ".tsx")) and len(raw) <= 4 * MIB:
            metadata.append((path, blob))
    if not assets:
        raise ValueError("empty pack")
    frames = 0
    for path, dimensions in grids:
        target = sheets.get(path.casefold())
        if not target:
            raise ValueError(f"missing PNG for grid {path!r}")
        make_grid(target, *dimensions)
        frames += len(target["frames"])
        if frames > MAX_FRAMES:
            raise ValueError("pack frame limit exceeded")
    for path, blob in metadata:
        try:
            frames += attach_sheet(path, (out / blob).read_bytes(), sheets) or 0
        except (KeyError, ValueError, ET.ParseError) as exc:
            warnings.append(f"sidecar {path} skipped: {exc}")
        if frames > MAX_FRAMES:
            raise ValueError("pack frame limit exceeded")
    hints = [a for a in assets if PurePosixPath(a["source"]).name.lower() == "tilesheet.txt"]
    if len(hints) == 1:
        hint = out / hints[0]["path"]
        if hint.stat().st_size <= 65536:
            text = hint.read_text(encoding="utf-8", errors="replace")
            for sheet in sheets.values():
                if "frames" not in sheet:
                    frames += kenney_grid(text, sheet)
                    if frames > MAX_FRAMES:
                        raise ValueError("pack frame limit exceeded")
    return dict(assets=assets, warnings=warnings)


def import_pack(slug, body, out, expected=None, grids=(), url=None):
    if not re.fullmatch(SLUG, slug):
        raise ValueError("invalid pack slug")
    if len(body) > MAX_ARCHIVE:
        raise ValueError("archive size limit exceeded")
    digest = hashlib.sha256(body).hexdigest()
    if expected and digest != expected.lower():
        raise ValueError(f"archive SHA-256 mismatch, got {digest}")
    if out.exists() or out.is_symlink():
        raise ValueError(f"output already exists: {out}")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as staging:
        stage = Path(staging) / "pack"
        stage.mkdir()
        with zipfile.ZipFile(io.BytesIO(body)) as archive:
            result = unpack(archive, stage, slug, grids)
        origin = {"slug": slug, "archiveSha256": digest}
        if url:
            origin.update(url=url, page=f"{INDEX}/{slug}", license="CC0-1.0")
        else:
            origin.update(local=True)
        result.update(pack=origin)
        write_json(stage / "manifest.json", result)
        stage.rename(out)
    return result


def grid_arg(value):
    try:
        path, spec = value.rsplit("=", 1)
        normalize(path)
        if not re.fullmatch(r"[1-9]\d{0,4},[1-9]\d{0,4}(?:,\d{1,5},\d{1,5})?", spec):
            raise ValueError()
        return path, tuple(map(int, spec.split(",")))
    except ValueError:
        raise argparse.ArgumentTypeError(f"{value!r}: expected IMAGE=W,H[,SPACING,MARGIN]") from None


def parse(argv):
    def nonempty(value):
        if not value:
            raise argparse.ArgumentTypeError("empty path")
        return Path(value)

    p = argparse.ArgumentParser(description=__doc__.splitlines()[0], allow_abbrev=False)
    sub = p.add_subparsers(dest="command", required=True)
    ls = sub.add_parser("list", allow_abbrev=False, help="search the offline catalog")
    ls.add_argument("query", nargs="?", default="")
    ls.add_argument("--catalog", type=nonempty, default=CATALOG)
    sync = sub.add_parser("discover", allow_abbrev=False, help="read the official paginated listing")
    sync.add_argument("output", type=nonempty)
    for command, help_text in (("fetch", "fetch an official CC0 ZIP"),
                               ("import", "import a local ZIP without network access")):
        parser = sub.add_parser(command, allow_abbrev=False, help=help_text)
        parser.add_argument("slug")
        if command == "import":
            parser.add_argument("archive", type=nonempty)
        parser.add_argument("output", type=nonempty, help="new directory")
        parser.add_argument("--sha256", help="require this archive digest before unpacking")
        parser.add_argument("--grid", type=grid_arg, default=[], action="append", metavar="IMAGE=W,H[,SPACING,MARGIN]")
    args = p.parse_args(argv)
    if args.command in ("import", "fetch"):
        if not re.fullmatch(SLUG, args.slug):
            p.error(f"invalid slug {args.slug!r}")
        if args.sha256 is not None and not re.fullmatch(r"[a-fA-F0-9]{64}", args.sha256):
            p.error(f"invalid --sha256 {args.sha256!r}")
        if len({name.casefold() for name, _ in args.grid}) != len(args.grid):
            p.error("duplicate --grid image")
    return args


def main(argv=None):
    args = parse(argv)
    if args.command == "list":
        packs = json.loads(args.catalog.read_text(encoding="utf-8"))["packs"]
        for pack in packs:
            fields = [pack["slug"], pack["title"], pack.get("category", ""), *pack.get("tags", [])]
            if args.query.casefold() in " ".join(fields).casefold():
                print(f"{pack['slug']}\t{pack['title']}\t{pack['url']}")
    elif args.command == "discover":
        data = discover()
        with args.output.open("x", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
            f.write("\n")
        print(f"{len(data['packs'])} packs in {args.output}")
    else:
        url = None
        if args.command == "fetch":
            url = release(args.slug)
            body = download(url, MAX_ARCHIVE)
        else:
            with args.archive.open("rb") as f:
                body = f.read(MAX_ARCHIVE + 1)
        data = import_pack(args.slug, body, args.output, args.sha256, args.grid, url)
        for warning in data["warnings"]:
            print(warning, file=sys.stderr)
        print(f"{len(data['assets'])} assets in {args.output}, ZIP SHA-256 {data['pack']['archiveSha256']}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, zipfile.BadZipFile, NotImplementedError) as e:
        sys.exit(f"packs: {e}")
