"""Validate the private compact browser staging lists against Roc manifests."""
import re
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ROOT / "packages"
WORLD = ROOT / "examples" / "roc-world" / "package.roc"


def required_packages(manifest):
    seen = set()
    required = set()
    pending = [manifest]
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        for rel in re.findall(r'"([^"\n]+/package\.roc)"', current.read_text()):
            dependency = (current.parent / rel).resolve()
            if dependency == WORLD:
                continue
            if dependency.parent.parent != PACKAGES:
                raise AssertionError(f"Unsupported staged dependency: {current} -> {dependency}")
            required.add(dependency.parent.name)
            pending.append(dependency)
    return required


class CompactDependencyClosure(unittest.TestCase):
    def test_all_private_compact_apps_have_complete_transitive_staging(self):
        script = (ROOT / "examples/roc-web-wasm/build-compact.sh").read_text()
        cases = {}
        for names, packages in re.findall(r"(?m)^([a-z][a-z0-9 -]+)\)\s+(?:source_dir=game\s+)?packages=\(([^)]*)\)", script):
            for name in names.split("|"):
                cases[name.strip()] = set(packages.split())
        # The combined drive/pet row uses a pipe; account for it explicitly
        # by extracting the declared row, not duplicating the package list.
        combined = re.search(r"(?m)^drive-time \| pet-feeding-calc\) packages=\(([^)]*)\)", script)
        self.assertIsNotNone(combined)
        for app in ("drive-time", "pet-feeding-calc"):
            cases[app] = set(combined.group(1).split())
        rain = (ROOT / "apps/rain-harvest-calc/web/build.sh").read_text()
        stage = re.search(r"(?m)^for pkg in ([a-z0-9 -]+); do$", rain)
        self.assertIsNotNone(stage)
        cases["rain-harvest-calc"] = set(stage.group(1).split())
        self.assertEqual(set(cases), {"whiteboard", "race-pace-splits", "drive-time", "pet-feeding-calc", "brass-lantern-if", "rain-harvest-calc"})
        for app, staged in cases.items():
            with self.subTest(app=app):
                source = "game" if app == "brass-lantern-if" else "core"
                manifest = ROOT / "apps" / app / source / "main.roc"
                self.assertEqual(staged, required_packages(manifest))


if __name__ == "__main__":
    unittest.main()
