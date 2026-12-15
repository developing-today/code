"""Index exported Roc modules without a compiler or a generated registry."""
from difflib import get_close_matches
import json
import re
import sys

PACKAGES = ("foundation", "interaction", "runtime", "scene", "sync", "live", "sim", "app-kit")
GENERATED = {("id-sprites", "Gallery"): "packages/id-sprites/ensure-gallery.sh"}


def manifests(root, include_all):
    packages = root / "packages"
    for name in PACKAGES:
        yield packages / f"id-{name}" / "package.roc", True
    if include_all:
        for folder in sorted(packages.glob("id-*")):
            if folder.name[3:] in PACKAGES:
                continue
            # Older package roots such as id-feed-reader use main.roc.
            for filename in ("package.roc", "main.roc"):
                path = folder / filename
                if path.is_file():
                    yield path, False
                    break


def package_alias(folder):
    # The sprite guide uses "sprites". Its isolated test's "kit" alias is
    # already taken by id-app-kit in a combined application.
    if folder.name == "id-sprites":
        return "sprites"
    # Prefer an alias already exercised by the package's public consumer.
    consumer = folder / "tests/package.roc"
    if consumer.is_file():
        match = re.search(r'\b([a-z][a-z0-9_]*)\s*:\s*"\.\./package\.roc"', consumer.read_text(encoding="utf-8"))
        if match:
            return match[1]
    return folder.name[3:].replace("-", "_")


def catalog(root, include_all=False):
    """Read manifest exports and signatures inside the matching module type."""
    for path, bundled in manifests(root, include_all):
        folder = path.parent
        manifest = path.read_text(encoding="utf-8")
        exports = re.search(r"^package\s*\[([^\]]+)\]", manifest, re.M)
        if not exports:
            raise ValueError(f"missing package exports in {path}")
        alias = package_alias(folder)
        for module in map(str.strip, exports[1].split(",")):
            if not module:
                continue
            if not re.fullmatch(r"[A-Z][A-Za-z0-9_]*", module):
                raise ValueError(f"invalid module name {module!r} in {path}")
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
            block = re.search(rf"^{module} := {{}}\.{{\n(.*?)^}}", source, re.M | re.S)
            members = re.findall(r"^    ([a-z][a-z0-9_]* : .+)$", block[1], re.M) if block else []
            doc = re.search(r"^## (.+)", source, re.M)
            if bundled and (not doc or not members):
                raise ValueError(f"missing module summary or signatures for {module}")
            summary = doc[1] if doc else f"See {folder.name}/{module}.roc"
            yield dict(package=folder.name, module=module, summary=summary,
                       path=path.relative_to(root).as_posix(), alias=alias,
                       signatures=members, bundled=bundled)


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
        matches.append(row)
        if not args.json:
            scope = "" if row["bundled"] else " (source only)"
            label = f"import {row['alias']}.{row['module']}" if members else row["path"]
            print(f"{row['package']}{scope}  {label}  {row['summary']}")
            for member in members:
                print(f"    {member}")
    if args.json:
        # Keep complete module metadata for editors, even on a member lookup.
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
