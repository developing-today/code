"""Index exported Roc modules and derive 5-host app compatibility matrices."""
from difflib import get_close_matches
import json
from pathlib import Path
import re
import sys
import tomllib

PACKAGES = ("foundation", "interaction", "runtime", "scene", "sync", "app-kit", "live")
GENERATED = {("id-sprites", "Gallery"): "packages/id-sprites/ensure-gallery.sh"}
MATRIX_HOSTS = ("web", "world", "stdio", "native", "android")
EXCLUDED_LEADERBOARD_IDS = frozenset({"pool", "super-backroom-pool"})
APP_SLUG = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
RESERVED_PROTO_IDS = frozenset({
    "__proto__", "constructor", "prototype", "toString", "valueOf", "hasOwnProperty",
})
KNOWN_PLATFORMS = frozenset({
    "roc-world", "roc-stdio", "roc-web-wasm", "roc-html",
    "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh",
})
ANDROID_DEFAULT_REFUSED = [
    "hover_enter", "hover_leave", "hover_move", "secondary_press", "pinch", "multi_touch",
]


def manifests(root, include_all):
    packages = root / "packages"
    for name in PACKAGES:
        yield packages / f"id-{name}" / "package.roc", True
    if include_all:
        for folder in sorted(packages.glob("id-*")):
            if folder.name[3:] in PACKAGES:
                continue
            # Older package roots can use main.roc.
            for filename in ("package.roc", "main.roc"):
                path = folder / filename
                if path.is_file():
                    yield path, False
                    break


def package_alias(manifest):
    folder = manifest.parent
    # Keep the published documentation alias, which is distinct from app-kit.
    if folder.name == "id-sprites":
        return "sprites"
    consumer = folder / "tests/package.roc"
    if consumer.is_file():
        for alias, relative in fixture_alias_bindings(consumer.read_text(encoding="utf-8")):
            if (consumer.parent / relative).resolve() == manifest.resolve():
                return alias
    return folder.name[3:].replace("-", "_")


def uncomment_manifest(source):
    return re.sub(r'"(?:\\.|[^"\\\n])*"|#[^\n]*',
                  lambda match: "" if match[0].startswith("#") else match[0], source)


def manifest_exports(source, path):
    exports = re.search(r"^package\s*\[([^\]]+)\]", uncomment_manifest(source), re.M)
    if not exports:
        raise ValueError(f"missing package exports in {path}")
    entries = [part.strip() for part in exports[1].split(",")]
    # A single trailing comma is allowed; leading and interior empty slots
    # describe an invalid header, not optional exports.
    if not entries[-1]:
        entries.pop()
    if any(not module for module in entries):
        raise ValueError(f"empty package export slot in {path}")
    modules = []
    seen = set()
    for module in entries:
        if not re.fullmatch(r"[A-Z][A-Za-z0-9_]*", module):
            raise ValueError(f"invalid module name {module!r} in {path}")
        if module in seen:
            raise ValueError(f"duplicate package export {module!r} in {path}")
        seen.add(module)
        modules.append(module)
    if not modules:
        raise ValueError(f"missing package exports in {path}")
    return modules


def module_summary(source):
    """The first sentence of a module's opening `##` block, across wrapped lines."""
    block = re.search(r"^## (.+(?:\n## .+)*)", source, re.M)
    if not block:
        return None
    text = " ".join(line.removeprefix("## ").strip() for line in block[1].splitlines())
    sentence = re.match(r"(.+?[.!?])(?:\s|$)", text)
    return sentence[1] if sentence else text


LIB = "examples/roc-world/package.roc"


def module_block(source, module):
    """The members block of `Module := ... .{ ... }`, whose header may wrap."""
    header = re.search(rf"^{re.escape(module)}(?:\([^()\n]*\))? := ", source, re.M)
    if not header:
        return None
    opening = re.compile(r"\.\{\n").search(source, header.end())
    if not opening:
        return None
    closing = re.compile(r"^\}", re.M).search(source, opening.end())
    return source[opening.end():closing.start()] if closing else None


def module_members(block):
    """Annotated members, and unannotated ones by their parameters."""
    text = uncomment_manifest(block)
    annotations = re.findall(
        r"^(?:    |\t)([a-z][a-z0-9_]* :[^\n]*(?:\n(?: {5,}|\t{2,})\S[^\n]*)*)", text, re.M,
    )
    members = [" ".join(line.strip() for line in annotation.splitlines())
               for annotation in annotations]
    # Open-record functions cannot be annotated in this Roc, so list
    # an unannotated member by its parameters instead of hiding it.
    annotated = {member.split(" :", 1)[0] for member in members}
    members += [
        f"{name} = |{params.strip()}|"
        for name, params in re.findall(r"^(?:    |\t)([a-z][a-z0-9_]*) = \|([^|\n]*)\|", text, re.M)
        if name not in annotated
    ]
    return members


def lib_catalog(root):
    """The shared world modules every app imports as `lib`, such as RocJson."""
    path = root / LIB
    if not path.is_file():
        return
    for module in manifest_exports(path.read_text(encoding="utf-8"), path):
        source = (path.parent / f"{module}.roc").read_text(encoding="utf-8")
        block = module_block(source, module)
        yield dict(package="roc-world", module=module,
                   summary=module_summary(source) or f"See examples/roc-world/{module}.roc",
                   path=LIB, alias="lib", signatures=module_members(block) if block else [],
                   bundled=False, lib=True)


def catalog(root, include_all=False, *, package=None):
    """Read manifest exports and signatures inside the matching module type."""
    for path, bundled in manifests(root, include_all):
        folder = path.parent
        if package is not None and folder.name != package:
            continue
        manifest = path.read_text(encoding="utf-8")
        alias = package_alias(path)
        for module in manifest_exports(manifest, path):
            module_path = folder / f"{module}.roc"
            generator = GENERATED.get((folder.name, module))
            if generator and not module_path.exists() and (root / generator).is_file():
                # Read-only discovery must work before the first build. Preserve
                # the exported name without inferring a generated signature.
                yield dict(package=folder.name, module=module,
                           summary=f"{module} is generated. Run bash {generator} from pkgs/id.",
                           path=path.relative_to(root).as_posix(), alias=alias,
                           signatures=[], bundled=bundled)
                continue
            source = module_path.read_text(encoding="utf-8")
            # Layout, Qr and Pdf also define other types with their own methods.
            # Index only the named module, excluding fields and private helpers.
            declaration = (
                rf"^{re.escape(module)}(?:\([^()\n]*\))? := "
                r"\{[^\n]*\}\.\{\n(.*?)^\}"
            )
            block = re.search(declaration, source, re.M | re.S)
            members = []
            if block:
                annotations = re.findall(
                    r"^    ([a-z][a-z0-9_]* :[^\n]*(?:\n {5,}\S[^\n]*)*)",
                    uncomment_manifest(block[1]), re.M,
                )
                members = [" ".join(line.strip() for line in annotation.splitlines())
                           for annotation in annotations]
                # Open-record functions cannot be annotated in this Roc, so list
                # an unannotated member by its parameters instead of hiding it.
                annotated = {member.split(" :", 1)[0] for member in members}
                members += [
                    f"{name} = |{params.strip()}|"
                    for name, params in re.findall(
                        r"^    ([a-z][a-z0-9_]*) = \|([^|\n]*)\|",
                        uncomment_manifest(block[1]), re.M,
                    )
                    if name not in annotated
                ]
            doc = module_summary(source)
            if bundled and (not doc or not members):
                raise ValueError(f"missing module summary or signatures for {module}")
            summary = doc or f"See {folder.name}/{module}.roc"
            yield dict(package=folder.name, module=module, summary=summary,
                       path=path.relative_to(root).as_posix(), alias=alias,
                       signatures=members, bundled=bundled)


def fixture_alias_bindings(source):
    """Read explicit (alias, path) bindings from the package header only."""
    code = uncomment_manifest(source)
    header = re.match(r'\s*package\s*\[[^\]]*\]\s*\{((?:[^"}]|"(?:\\.|[^"\\\n])*")*)\}', code)
    if not header:
        return []
    return re.findall(r'(?:^|,)\s*([a-z][a-z0-9_]*)\s*:\s*"(\.\.?/[^"\\\n]+\.roc)"\s*(?=,|$)', header[1])


def fixture_package_aliases(source):
    """Read fixture paths for inventory without treating other strings as imports."""
    return [path for _, path in fixture_alias_bindings(source)]


def package_inventory(root):
    """Report package manifests and observed fixture paths, not test verdicts."""
    from roc_package_import_policy import inspect_packages, package_tier, required_package_findings

    inspected, scan_findings = inspect_packages(root / "packages")
    violations = [*scan_findings, *required_package_findings(inspected)]
    if violations:
        raise ValueError("Roc package inventory found policy or manifest issues:\n" + "\n".join(violations))
    observations = {name: (policy, imports) for name, policy, imports in inspected}
    inventory = {}
    for module in catalog(root, include_all=True):
        name = module["package"]
        policy, imports = observations[name]
        row = inventory.setdefault(name, {
            "package": name,
            "manifest": module["path"],
            "modules": [],
            "bundled": module["bundled"],
            "import_policy": policy,
            "import_tier": package_tier(policy, imports),
            "import_observations": imports,
            "consumer_manifests": [],
            "has_consumer_example": (
                root / "packages" / name / "tests" / "Consumer.roc").is_file(),
        })
        row["modules"].append(module["module"])

    if set(inventory) != set(observations):
        raise ValueError("Roc package inventory differs from the manifest index")

    by_manifest = {(root / row["manifest"]).resolve(): row for row in inventory.values()}
    # The starter witness is itself a behavioral consumer of sibling libraries,
    # unlike ordinary production manifests that merely declare dependencies.
    fixtures = sorted((*root.glob("packages/*/tests/package.roc"),
                       *root.glob("scripts/roc-fixtures/*/package.roc"),
                       *root.glob("packages/id-starter-witness/package.roc")))
    for fixture in fixtures:
        source = fixture.read_text(encoding="utf-8")
        relative = fixture.relative_to(root).as_posix()
        for alias in fixture_package_aliases(source):
            row = by_manifest.get((fixture.parent / alias).resolve())
            if row is not None and relative not in row["consumer_manifests"]:
                row["consumer_manifests"].append(relative)
    for row in inventory.values():
        # #26105: a package with neither a consumer manifest nor a
        # tests/Consumer.roc example has no compiled consumer witness;
        # flag the gap in the catalogue instead of leaving it implicit.
        row["test_gap"] = not row["consumer_manifests"] \
            and not row["has_consumer_example"]
    return [inventory[name] for name in sorted(inventory)]


def conformance_record(rows):
    """Render the living conformance record (#26124) as markdown.

    One row per package: claimed surface (exported modules), purity
    claim (import policy), and the observed witness -- consumer
    manifests and/or a tests/Consumer.roc example -- or an explicit
    GAP when neither exists. This records witness *presence* from the
    inventory; it is not a test verdict, and regenerating it after a
    surface change is what makes the record living rather than prose.
    """
    def cell(text):
        return text.replace("|", "\\|")

    witnessed = sum(1 for row in rows if not row["test_gap"])
    lines = [
        "# Roc package conformance record",
        "",
        "Generated by `roc-kit packages --conformance` from the package",
        "inventory; do not edit by hand. Witness = observed consumer",
        "manifest and/or `tests/Consumer.roc` example (presence, not a",
        "test verdict). GAP = no compiled consumer witness observed.",
        "Import tier is the source guard classification, not proof of runtime purity.",
        "",
        f"Packages: {len(rows)} | witnessed: {witnessed} | "
        f"gaps: {len(rows) - witnessed}",
        "",
        "| Package | Surface (exported modules) | Zero-dependency claim | Import tier | Witness |",
        "| --- | --- | --- | --- | --- |",
    ]
    for row in rows:
        witnesses = list(row["consumer_manifests"])
        if row["has_consumer_example"]:
            witnesses.append(f"packages/{row['package']}/tests/Consumer.roc")
        witness = "; ".join(f"`{path}`" for path in witnesses) \
            if witnesses else "**GAP — no witness**"
        lines.append(
            f"| `{row['package']}` | {cell(', '.join(row['modules']))} "
            f"| {row['import_policy']} | {row['import_tier']} | {cell(witness)} |")
    return "\n".join(lines) + "\n"


EXTRACTION_CATALOG_FIELDS = (
    "package", "manifest", "modules", "bundled", "import_policy", "import_tier",
    "consumer_manifests", "has_consumer_example", "test_gap",
)


def extraction_catalog(rows):
    """Stable source catalogue; no line-number drift or unverified verdicts."""
    return {
        "format": "id.roc-extraction-catalog.v1",
        "packages": [{key: row[key] for key in EXTRACTION_CATALOG_FIELDS}
                     for row in rows],
    }


def extraction_catalog_json(rows):
    def format_value(value, depth=0, column=0):
        if isinstance(value, dict):
            if not value:
                return "{}"
            child_indent = " " * ((depth + 1) * 2)
            lines = ["{"]
            items = list(value.items())
            for index, (key, item) in enumerate(items):
                rendered_key = json.dumps(key, ensure_ascii=False)
                item_column = len(child_indent) + len(rendered_key) + 2
                lines.append(
                    f"{child_indent}{rendered_key}: "
                    f"{format_value(item, depth + 1, item_column)}"
                    f"{',' if index + 1 < len(items) else ''}"
                )
            lines.append(" " * (depth * 2) + "}")
            return "\n".join(lines)
        if isinstance(value, list):
            if not value:
                return "[]"
            if all(not isinstance(item, (dict, list)) for item in value):
                inline = "[" + ", ".join(
                    json.dumps(item, ensure_ascii=False) for item in value
                ) + "]"
                if column + len(inline) <= 120:
                    return inline
            child_indent = " " * ((depth + 1) * 2)
            lines = ["["]
            for index, item in enumerate(value):
                lines.append(
                    child_indent
                    + format_value(item, depth + 1, len(child_indent))
                    + ("," if index + 1 < len(value) else "")
                )
            lines.append(" " * (depth * 2) + "]")
            return "\n".join(lines)
        return json.dumps(value, ensure_ascii=False)

    return format_value(extraction_catalog(rows)) + "\n"


def show_packages(root, args):
    rows = package_inventory(root)
    if getattr(args, "catalog_json", False) or getattr(args, "check_catalog", False):
        if (args.package or args.json or args.without_consumers or args.consumer_manifest
                or args.require_consumers or getattr(args, "conformance", False)):
            print("catalogue options require the full unfiltered inventory", file=sys.stderr)
            return 2
        expected = extraction_catalog_json(rows)
        if args.catalog_json:
            print(expected, end="")
            return 0
        path = root / "packages/packages_inventory.json"
        def unique_fields(pairs):
            result = {}
            for key, value in pairs:
                if key in result:
                    raise ValueError("duplicate extraction catalogue field")
                result[key] = value
            return result
        try:
            actual = json.loads(path.read_text(encoding="utf-8"),
                                object_pairs_hook=unique_fields)
        except (OSError, UnicodeError, ValueError):
            actual = None
        if json.dumps(actual, sort_keys=True) != json.dumps(extraction_catalog(rows), sort_keys=True):
            print("Stale extraction catalogue: run roc-kit packages --catalog-json "
                  "and update packages/packages_inventory.json", file=sys.stderr)
            return 1
        print(f"Extraction catalogue matches all {len(rows)} package rows")
        return 0
    if args.package:
        selected = [row for row in rows if row["package"] == args.package]
        if not selected:
            if args.json:
                print("[]")
            near = get_close_matches(args.package, [row["package"] for row in rows], n=1)
            suggestion = f" Try {near[0]!r}." if near else ""
            print(f"Unknown Roc package {args.package!r}.{suggestion} Use `roc-kit packages` to list packages.",
                  file=sys.stderr)
            return 1
        rows = selected
    missing = [row["package"] for row in rows if not row["consumer_manifests"]] if args.require_consumers else []
    if args.without_consumers:
        rows = [row for row in rows if not row["consumer_manifests"]]
    elif args.consumer_manifest:
        rows = [row for row in rows if args.consumer_manifest in row["consumer_manifests"]]
    if getattr(args, "conformance", False):
        if args.json:
            print("--conformance and --json are mutually exclusive", file=sys.stderr)
            return 2
        print(conformance_record(rows), end="")
    elif args.json:
        print(json.dumps(rows, indent=2))
    else:
        for row in rows:
            fixtures = row["consumer_manifests"]
            witness = ", ".join(fixtures) if fixtures else "no consumer manifest found"
            gap = " [test gap]" if row["test_gap"] else ""
            print(f"{row['package']}: {', '.join(row['modules'])} "
                  f"({row['import_policy']}/{row['import_tier']}){gap}")
            print(f"    {row['manifest']} | {witness}")
    if missing:
        print("No Roc consumer manifest found for: " + ", ".join(missing), file=sys.stderr)
        return 1
    return 0


def matching_members(row, terms):
    """Keep all signatures for a module match and narrow text for member queries."""
    module = row["module"]
    names = [module, f"{row['alias']}.{module}", f"{row['package']}.{module}"]
    heading = " ".join([row["package"], *names]).casefold()
    summary = row["summary"].casefold()
    remaining = [term for term in terms if term not in heading]
    if not remaining:
        return row["signatures"]
    # A method can also occur in the description (e.g. "undo"). Prefer
    # the actual signature in that case, without losing summary-only hits.
    selected = []
    for signature in row["signatures"]:
        qualified = " ".join(f"{name}.{signature}" for name in names).casefold()
        if all(term in qualified or term in summary for term in remaining) and any(
            term in qualified for term in remaining
        ):
            selected.append(signature)
    if not selected and all(term in summary for term in remaining):
        return row["signatures"]
    # A qualified member query ("History.undo") names one member exactly, so
    # prefer it over members that merely start with it (undo_depth).
    exact = [
        signature for signature in selected
        if any(f"{name}.{signature}".casefold().startswith((f"{term} :", f"{term} ="))
               for name in names for term in remaining)
    ]
    return exact or selected or None


def show(root, args):
    rows = list(catalog(root, args.all, package=args.package))
    if args.package in (None, "roc-world", "lib"):
        rows += list(lib_catalog(root))
    terms = args.query.casefold().split()
    matches = []
    for row in rows:
        members = matching_members(row, terms)
        if members is None:
            continue
        matches.append(dict(row, signatures=members) if args.json and args.matched_signatures else row)
        if not args.json:
            scope = "" if row["bundled"] or row.get("lib") else " (source only)"
            label = f"import {row['alias']}.{row['module']}" if members else row["path"]
            print(f"{row['package']}{scope}  {label}  {row['summary']}")
            for member in members:
                print(f"    {member}")
    if args.json:
        # Keep the full module for editors unless they opt into matched signatures.
        print(json.dumps(matches, indent=2))
    if matches:
        return 0
    if args.package and not rows:
        packages = {path.parent.name: bundled for path, bundled in manifests(root, True)
                    if path.is_file()}
        if args.package in packages:
            if not args.all and not packages[args.package]:
                print(f"Roc package {args.package!r} is source only. Use --all to include it.",
                      file=sys.stderr)
            else:
                print(f"No public Roc modules found in package {args.package!r}.", file=sys.stderr)
        else:
            near = get_close_matches(args.package, sorted(packages), n=1)
            suggestion = f" Try {near[0]!r}." if near else ""
            print(f"Unknown Roc package {args.package!r}.{suggestion} Use `roc-kit packages` to list packages.",
                  file=sys.stderr)
        return 1
    choices = {row["module"].casefold(): row["module"] for row in rows}
    near = get_close_matches(args.query.casefold(), choices, n=1)
    hint = f"Try {choices[near[0]]}." if near else "Try a shorter search."
    if args.package:
        print(f"No Roc modules matched {args.query!r} in {args.package!r}. {hint}", file=sys.stderr)
    else:
        if not args.all:
            hint += " Use --all to search other ID packages."
        print(f"No Roc modules matched {args.query!r}. {hint}", file=sys.stderr)
    return 1


def _load_receipts_index(path):
    if path is None or not path.is_file():
        return {}
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    index = {}
    for entry in data.get("receipt", []):
        app = entry.get("app")
        surface = entry.get("surface")
        if app and surface:
            index.setdefault((app, surface), []).append(entry)
    return index


def _inspect_result_kind(blob, has_app_result):
    if not has_app_result:
        return None
    for pattern in (
        r'key:\s*"result_kind",\s*value:\s*RocJson\.String\("([a-z_]+)"\)',
        r'\\"result_kind\\":\\"([a-z_]+)\\"',
        r'"result_kind":"([a-z_]+)"',
        r'key:\s*"result_kind",\s*value:\s*RocJson\.String\(\s*if\b[^)]*\{\s*"([a-z_]+)"\s*\}\s*else\s*\{\s*"progress"\s*\}\s*\)',
    ):
        match = re.search(pattern, blob, re.S)
        if match:
            return match.group(1)
    if "RunEnvelope.encode_run_records" in blob:
        if "result_kind: Score(" in blob or "RunEnvelope.solo_points(" in blob:
            return "score"
        if "result_kind: Match" in blob:
            return "match"
        if "result_kind: Completion" in blob:
            return "completion"
    return None


def _inspect_roc_support(app_dir, program):
    sources = []
    for folder in (app_dir / "core", app_dir / "game"):
        if folder.is_dir():
            sources.extend(sorted(folder.glob("*.roc")))
    if not sources and isinstance(program.get("source"), str):
        candidate = app_dir / program["source"]
        if candidate.is_dir():
            sources.extend(sorted(candidate.glob("*.roc")))
        elif candidate.is_file() and candidate.suffix == ".roc":
            sources.append(candidate)
    blob = "\n".join(path.read_text(encoding="utf-8", errors="replace") for path in sources)
    has_seed = bool(
        re.search(r"\binit\s*=\s*\|\s*seed\b", blob)
        or "Seed." in blob
        or '"seed"' in blob
    )
    has_settings = bool(
        "Settings." in blob
        or '"settings"' in blob
        or "apply_settings" in blob
        or "pacifism.start" in blob
    )
    code = uncomment_manifest(blob)
    has_pause_next_tick = bool(
        re.search(r"\bTickLoop\.", code)
        or (
            re.search(r'(?<!\\)"next_tick"', code)
            and re.search(r"\bpaused?\b", code)
        )
    )
    has_snapshot_restore = bool(
        ("snapshot :" in blob and "restore :" in blob)
        or ("RunEnvelope.encode_snapshot" in blob and "RunEnvelope.decode_snapshot" in blob)
    )
    # Midway games delegate the app_result JSON to the shared record encoder.
    midway_completion = (
        "packages/id-midway-kit/package.roc" in blob
        and "import kit.Record" in blob
        and "Record.completion(" in blob
    )
    has_app_result = midway_completion or bool(
        re.search(
            r'(?:key:\s*"app_result"|\\"app_result\\":|"app_result":|RunEnvelope\.encode_run_records)',
            blob,
        )
    )
    result_kind = "completion" if midway_completion else _inspect_result_kind(blob, has_app_result)
    return {
        "has_seed": has_seed,
        "has_settings": has_settings,
        "has_pause_next_tick": has_pause_next_tick,
        "has_snapshot_restore": has_snapshot_restore,
        "has_app_result": has_app_result,
        "result_kind": result_kind,
    }


def _valid_confined_relative_path(raw):
    if not isinstance(raw, str) or not raw or raw.strip() != raw or "\x00" in raw:
        return False
    if raw.startswith("/") or "\\" in raw:
        return False
    parts = raw.split("/")
    return all(part and part not in (".", "..") for part in parts)


def _valid_web_route(raw):
    if not isinstance(raw, str) or not raw.startswith("/") or "?" in raw or "#" in raw or "\x00" in raw:
        return False
    if any(ch.isspace() for ch in raw):
        return False
    parts = raw.split("/")[1:]
    return all(part and part not in (".", "..") for part in parts)


def _evaluate_app_manifest(manifest_path, receipts_index, selected_hosts):
    folder = manifest_path.parent
    data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    app = data.get("app")
    if not isinstance(app, dict):
        raise ValueError(f"{manifest_path}: missing [app] table")
    app_id = app.get("id")
    if (
        not isinstance(app_id, str)
        or len(app_id) > 128
        or not APP_SLUG.fullmatch(app_id)
        or app_id in RESERVED_PROTO_IDS
    ):
        raise ValueError(f"{manifest_path}: invalid app.id {app_id!r}")
    if app_id != folder.name:
        raise ValueError(f"{manifest_path}: app.id {app_id!r} != folder {folder.name!r}")
    name = app.get("name")
    if not isinstance(name, str) or not name.strip():
        raise ValueError(f"{manifest_path}: app.name must be non-empty")
    if "purity" in app and app["purity"] not in ("pure", "impure"):
        raise ValueError(f"{manifest_path}: app.purity must be pure or impure")

    program = data.get("program") if "program" in data else {}
    if not isinstance(program, dict):
        raise ValueError(f"{manifest_path}: [program] must be a table")
    kind = program.get("kind") if "kind" in program else ""
    if not isinstance(kind, str) or not kind.strip():
        raise ValueError(f"{manifest_path}: program.kind must be non-empty")

    platforms = data.get("platforms") if "platforms" in data else {}
    if not isinstance(platforms, dict):
        raise ValueError(f"{manifest_path}: [platforms] must be a table")
    if "supported" in platforms:
        supported = platforms["supported"]
        if (
            not isinstance(supported, list)
            or len(supported) > 32
            or not all(isinstance(item, str) for item in supported)
            or len(set(supported)) != len(supported)
        ):
            raise ValueError(f"{manifest_path}: platforms.supported must be distinct strings (<= 32)")
    else:
        supported = []
    unknown_platforms = set(supported) - KNOWN_PLATFORMS
    if unknown_platforms:
        raise ValueError(f"{manifest_path}: unknown platforms {sorted(unknown_platforms)}")

    if "default_surface" in platforms and platforms["default_surface"] not in ("screen", "semantic", "text"):
        raise ValueError(f"{manifest_path}: platforms.default_surface must be screen, semantic, or text")
    if "purity" in platforms and platforms["purity"] not in ("pure", "impure"):
        raise ValueError(f"{manifest_path}: platforms.purity must be pure or impure")
    if "line_mode" in platforms and not isinstance(platforms["line_mode"], bool):
        raise ValueError(f"{manifest_path}: platforms.line_mode must be a boolean")
    if "permissions" in platforms:
        raw_perms = platforms["permissions"]
        if (
            not isinstance(raw_perms, list)
            or len(raw_perms) > 64
            or not all(
                isinstance(item, str)
                and bool(item)
                and item == item.strip()
                and "\x00" not in item
                and "\n" not in item
                and "\r" not in item
                for item in raw_perms
            )
            or len(set(raw_perms)) != len(raw_perms)
        ):
            raise ValueError(f"{manifest_path}: platforms.permissions must be distinct non-empty strings")
        permissions = list(raw_perms)
    else:
        permissions = []

    wasm_bundle = platforms.get("wasm_bundle")
    if "wasm_bundle" in platforms and not _valid_confined_relative_path(wasm_bundle):
        raise ValueError(f"{manifest_path}: platforms.wasm_bundle must be a non-empty relative path")

    interfaces = data.get("interfaces") if "interfaces" in data else {}
    if not isinstance(interfaces, dict):
        raise ValueError(f"{manifest_path}: [interfaces] must be a table")
    web_iface = interfaces.get("web") if "web" in interfaces else None
    cli_iface = interfaces.get("cli") if "cli" in interfaces else None
    if "input" in interfaces:
        input_iface = interfaces["input"]
        if not isinstance(input_iface, dict):
            raise ValueError(f"{manifest_path}: [interfaces.input] must be a table")
        for key, value in input_iface.items():
            if (
                key in RESERVED_PROTO_IDS
                or not isinstance(value, list)
                or len(value) > 64
                or not all(
                    isinstance(item, str) and "\x00" not in item and "\n" not in item and "\r" not in item
                    for item in value
                )
            ):
                raise ValueError(f"{manifest_path}: interfaces.input.{key} must be a list of strings")
    else:
        input_iface = {}

    if "web" in interfaces:
        if not isinstance(web_iface, dict):
            raise ValueError(f"{manifest_path}: [interfaces.web] must be a table")
        if web_iface.get("mode") not in ("adapter", "direct") or not _valid_web_route(web_iface.get("route")):
            raise ValueError(f"{manifest_path}: [interfaces.web] requires valid mode and route")

    cli_commands = []
    if "cli" in interfaces:
        if not isinstance(cli_iface, dict):
            raise ValueError(f"{manifest_path}: [interfaces.cli] must be a table")
        raw_cmds = cli_iface.get("commands")
        if (
            not isinstance(raw_cmds, list)
            or not raw_cmds
            or len(raw_cmds) > 128
            or not all(
                isinstance(c, str)
                and bool(c.strip())
                and c == c.strip()
                and "\x00" not in c
                and "\n" not in c
                and "\r" not in c
                for c in raw_cmds
            )
            or len(set(raw_cmds)) != len(raw_cmds)
        ):
            raise ValueError(f"{manifest_path}: interfaces.cli.commands must be non-empty distinct strings")
        cli_commands = list(raw_cmds)

    world_only = (
        kind == "roc-world"
        and supported == ["roc-world"]
        and wasm_bundle is None
        and web_iface is None
        and cli_iface is None
    )
    if not (world_only or web_iface is not None or cli_iface is not None):
        raise ValueError(f"{manifest_path}: requires [interfaces.cli], [interfaces.web], or world-only roc-world")

    has_core_layout = kind != "local-service" and (kind == "roc-core" or (folder / "core/main.roc").is_file())
    has_web_wasm = "roc-web-wasm" in supported or kind == "roc-web-wasm"
    has_world = "roc-world" in supported or kind == "roc-world"
    has_stdio = "roc-stdio" in supported or cli_iface is not None or kind == "roc-stdio"
    has_web = has_web_wasm or web_iface is not None or kind == "local-service"
    if has_core_layout:
        has_web_wasm = has_web_wasm and (folder / "web/main.roc").is_file()
        has_world = has_world and (folder / "program/main.roc").is_file()
        has_stdio = has_stdio and (folder / "stdio/main.roc").is_file()
        has_web = has_web_wasm or (web_iface is not None and (folder / "web/main.roc").is_file())

    run_support = _inspect_roc_support(folder, program)
    excluded = app_id in EXCLUDED_LEADERBOARD_IDS
    if excluded:
        leaderboard_eligible = False
        exclusion_reason = "pool_has_no_score"
    elif kind == "local-service":
        leaderboard_eligible = False
        exclusion_reason = "local_service"
    elif not run_support["has_app_result"]:
        leaderboard_eligible = False
        exclusion_reason = "no_app_result"
    else:
        leaderboard_eligible = True
        exclusion_reason = None

    def receipts_for(surfaces):
        found = []
        for surface in surfaces:
            found.extend(receipts_index.get((app_id, surface), []))
        return found

    host_rows = {}
    for host in selected_hosts:
        if host == "web":
            rc = receipts_for(("host:roc-web-wasm", "interface:web"))
            status = "supported" if has_web else "unsupported"
            src = (
                "platforms.supported:roc-web-wasm" if has_web_wasm
                else "interfaces.web" if (web_iface is not None and has_web)
                else "omits:web/main.roc" if (web_iface is not None and has_core_layout)
                else "omits:roc-web-wasm"
            )
            web_refused = ["pinch", "multi_touch"]
            if not (isinstance(web_iface, dict) and web_iface.get("context_menu") == "app"):
                web_refused.append("secondary_press")
            row = {
                "host": "web",
                "declared": has_web,
                "status": status,
                "declaration_source": src,
                "route": web_iface.get("route") if isinstance(web_iface, dict) else None,
                "wasm_bundle": wasm_bundle,
                "input_capabilities": {
                    "declared": input_iface.get("web", []),
                    "refused": web_refused,
                },
            }
        elif host == "world":
            rc = receipts_for(("host:roc-world",))
            status = "supported" if has_world else "unsupported"
            row = {
                "host": "world",
                "declared": has_world,
                "status": status,
                "declaration_source": (
                    "platforms.supported:roc-world" if has_world
                    else "omits:program/main.roc" if has_core_layout
                    else f"program.kind:{kind}"
                ),
                "permissions": permissions,
                "purity": platforms.get("purity") if "purity" in platforms else app.get("purity"),
                "input_capabilities": {
                    "declared": input_iface.get("native", []),
                    "refused": ["pinch", "multi_touch"],
                },
            }
        elif host == "stdio":
            rc = receipts_for(("host:roc-stdio", "interface:cli"))
            status = "supported" if has_stdio else "unsupported"
            row = {
                "host": "stdio",
                "declared": has_stdio,
                "status": status,
                "declaration_source": (
                    "platforms.supported:roc-stdio" if (has_stdio and "roc-stdio" in supported)
                    else "interfaces.cli" if (has_stdio and cli_iface is not None)
                    else "omits:stdio/main.roc" if (cli_iface is not None and has_core_layout)
                    else "omits:roc-stdio"
                ),
                "line_mode": bool(platforms.get("line_mode", False)),
                "cli_commands": cli_commands,
                "input_capabilities": {
                    "declared": input_iface.get("tui", []),
                    "refused": ["long_press", "pinch", "multi_touch"],
                },
            }
        elif host == "native":
            rc = receipts_for(("host:native",))
            status = "supported" if has_world else "unsupported"
            row = {
                "host": "native",
                "declared": has_world,
                "status": status,
                "declaration_source": "shell:id-native-shell(/id-world/1)" if has_world else "requires:roc-world",
                "transport": "/id-world/1" if has_world else None,
                "input_capabilities": {
                    "declared": input_iface.get("native", []),
                    "refused": ["pinch", "multi_touch"],
                },
            }
        else:  # android
            rc = receipts_for(("host:android", "interface:android"))
            offline_apk = bool(has_web_wasm and web_iface is not None)
            remote_world = bool(has_world)
            if offline_apk and (remote_world or kind == "roc-web-wasm"):
                status = "supported"
                src = "apk:offline-wasm" + ("+remote:/id-world/1" if remote_world else "")
            elif remote_world:
                status = "degraded"
                src = "shell:id-android-remote(/id-world/1);no-offline-apk"
            else:
                status = "unsupported"
                src = "requires:roc-web-wasm|roc-world"
            row = {
                "host": "android",
                "declared": offline_apk or remote_world,
                "status": status,
                "declaration_source": src,
                "offline_apk": offline_apk,
                "remote_world": remote_world,
                "input_capabilities": {
                    "declared": input_iface.get("android", []),
                    "refused": list(ANDROID_DEFAULT_REFUSED),
                },
            }
        row["evidence_basis"] = "manifest-declaration"
        row["receipt_status"] = "historical-receipt" if rc else "unverified"
        row["receipt_count"] = len(rc)
        host_rows[host] = row

    return {
        "id": app_id,
        "name": name,
        "version": app.get("version"),
        "manifest": str(manifest_path),
        "program_kind": kind,
        "world_only": world_only,
        "default_surface": platforms.get("default_surface"),
        "run_schema": "id.run/v1",
        "run_replay_support": run_support,
        "leaderboard_eligible": leaderboard_eligible,
        "leaderboard_exclusion_reason": exclusion_reason,
        "evidence_basis": "manifest-declaration",
        "hosts": host_rows,
    }


def host_compatibility_matrix(root, *, apps=None, hosts=None, project=None, receipts_path=None):
    """Derive a 5-host (web, world, stdio, native, android) matrix from app.toml files."""
    selected_hosts = tuple(hosts) if hosts else MATRIX_HOSTS
    unknown_hosts = set(selected_hosts) - set(MATRIX_HOSTS)
    if unknown_hosts:
        raise ValueError(f"unknown host(s): {', '.join(sorted(unknown_hosts))}")

    if project is not None:
        manifest = project / "app.toml"
        if not manifest.is_file():
            raise ValueError(f"missing app.toml in project: {project}")
        manifest_paths = [manifest]
    else:
        manifest_paths = sorted((root / "apps").glob("*/app.toml"))
        tutorial = root / "examples/tutorials/notes-wall/app.toml"
        if tutorial.is_file():
            manifest_paths.append(tutorial)

    if receipts_path is not None:
        if not receipts_path.is_file():
            raise ValueError(f"receipts file not found: {receipts_path}")
        receipts_index = _load_receipts_index(receipts_path)
    else:
        default_receipts = root / "book/reference/app-receipts.toml"
        receipts_index = _load_receipts_index(default_receipts)

    wanted_apps = set(apps or ())
    evaluated = []
    seen_ids = set()
    errors = []
    for path in manifest_paths:
        try:
            row = _evaluate_app_manifest(path, receipts_index, selected_hosts)
        except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError, ValueError) as exc:
            errors.append(str(exc))
            continue
        if row["id"] in seen_ids:
            errors.append(f"duplicate app.id: {row['id']}")
            continue
        seen_ids.add(row["id"])
        if not wanted_apps or row["id"] in wanted_apps:
            evaluated.append(row)

    missing_apps = sorted(wanted_apps - seen_ids)
    if missing_apps:
        errors.append("unknown app(s): " + ", ".join(missing_apps))

    evaluated.sort(key=lambda item: item["id"])
    for row in evaluated:
        for host in selected_hosts:
            if host not in row["hosts"]:
                errors.append(f"{row['id']}: missing {host} host entry")
            elif row["hosts"][host]["evidence_basis"] != "manifest-declaration":
                errors.append(f"{row['id']}.{host}: invalid evidence_basis")
        if row["id"] in EXCLUDED_LEADERBOARD_IDS and row["leaderboard_eligible"]:
            errors.append(f"{row['id']}: excluded pool fixture must not be leaderboard_eligible")
        if row["id"] == "pool-chemistry" and row["leaderboard_exclusion_reason"] == "pool_has_no_score":
            errors.append("pool-chemistry must never be excluded as pool")

    return {
        "schema": "id.host-matrix/v1",
        "hosts": list(selected_hosts),
        "app_count": len(evaluated),
        "apps": evaluated,
        "errors": errors,
    }


def show_matrix(root, args):
    matrix = host_compatibility_matrix(
        root,
        apps=args.app,
        hosts=args.host,
        project=args.project,
        receipts_path=args.receipts,
    )
    if args.json:
        print(json.dumps(matrix, indent=2))
    else:
        for app in matrix["apps"]:
            host_summary = "  ".join(
                f"{host}={app['hosts'][host]['status']}({app['hosts'][host]['receipt_status']})"
                for host in matrix["hosts"]
            )
            lb = "eligible" if app["leaderboard_eligible"] else f"excluded({app['leaderboard_exclusion_reason']})"
            print(f"{app['id']} [{app['program_kind']}] lb={lb}  {host_summary}")
        print(f"Apps: {matrix['app_count']} | Hosts: {', '.join(matrix['hosts'])}")
    for err in matrix["errors"]:
        print(f"roc-kit matrix: {err}", file=sys.stderr)
    if matrix["errors"]:
        return 1
    if args.verify and matrix["app_count"] == 0:
        print("roc-kit matrix: no apps verified", file=sys.stderr)
        return 1
    return 0
