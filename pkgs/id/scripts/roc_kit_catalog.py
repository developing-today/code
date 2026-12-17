"""Index exported Roc modules without a compiler or a generated registry."""
from difflib import get_close_matches
import json
import re
import sys

PACKAGES = ("foundation", "interaction", "runtime", "scene", "sync", "app-kit", "live")
GENERATED = {("id-sprites", "Gallery"): "packages/id-sprites/ensure-gallery.sh"}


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


def catalog(root, include_all=False):
    """Read manifest exports and signatures inside the matching module type."""
    for path, bundled in manifests(root, include_all):
        folder = path.parent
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
                r"(?:\{[^\n]*\}|[A-Z][A-Za-z0-9_]*)\.\{\n(.*?)^\}"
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
            doc = re.search(r"^## (.+)", source, re.M)
            if bundled and (not doc or not members):
                raise ValueError(f"missing module summary or signatures for {module}")
            summary = doc[1] if doc else f"See {folder.name}/{module}.roc"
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
    from roc_package_import_policy import inspect_packages

    inspected, violations = inspect_packages(root / "packages")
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
            "import_observations": imports,
            "consumer_manifests": [],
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
    return [inventory[name] for name in sorted(inventory)]


def show_packages(root, args):
    rows = package_inventory(root)
    if args.json:
        print(json.dumps(rows, indent=2))
    else:
        for row in rows:
            fixtures = row["consumer_manifests"]
            witness = ", ".join(fixtures) if fixtures else "no consumer manifest found"
            print(f"{row['package']}: {', '.join(row['modules'])} ({row['import_policy']})")
            print(f"    {row['manifest']} | {witness}")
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
    return selected or None


def show(root, args):
    rows = list(catalog(root, args.all))
    terms = args.query.casefold().split()
    matches = []
    for row in rows:
        members = matching_members(row, terms)
        if members is None:
            continue
        matches.append(dict(row, signatures=members) if args.json and args.matched_signatures else row)
        if not args.json:
            scope = "" if row["bundled"] else " (source only)"
            label = f"import {row['alias']}.{row['module']}" if members else row["path"]
            print(f"{row['package']}{scope}  {label}  {row['summary']}")
            for member in members:
                print(f"    {member}")
    if args.json:
        # Keep the full module for editors unless they opt into matched signatures.
        print(json.dumps(matches, indent=2))
    if matches:
        return 0
    choices = {row["module"].casefold(): row["module"] for row in rows}
    near = get_close_matches(args.query.casefold(), choices, n=1)
    hint = f"Try {choices[near[0]]}." if near else "Try a shorter search."
    if not args.all:
        hint += " Use --all to search other ID packages."
    print(f"No Roc modules matched {args.query!r}. {hint}", file=sys.stderr)
    return 1
