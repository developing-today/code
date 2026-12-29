import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import cargo_virtual_workspace_resolver_lint as lint


def manifest(resolver=None, package=False, target=None):
    workspace = {"members": ["crates/*"]}
    if resolver is not None:
        workspace["resolver"] = resolver
    data = {"workspace": workspace}
    if package:
        data["package"] = {"name": "root", "edition": "2021"}
    if target is not None:
        data["target"] = target
    return data


CFG_DEPS = {"cfg(windows)": {"dependencies": {"winapi": "0.3"}}}


class CargoVirtualWorkspaceResolverLintTests(unittest.TestCase):
    def test_missing_resolver_with_cfg_dependencies_is_flagged(self):
        findings = lint.validate_manifest(manifest(target=CFG_DEPS))
        self.assertEqual(len(findings), 1)
        self.assertIn('resolver = "2"', findings[0])

    def test_resolver_one_with_cfg_dependencies_is_flagged(self):
        findings = lint.validate_manifest(manifest(resolver="1", target=CFG_DEPS))
        self.assertEqual(len(findings), 1)

    def test_resolver_two_and_three_are_allowed(self):
        for resolver in ("2", "3"):
            with self.subTest(resolver=resolver):
                self.assertEqual(
                    lint.validate_manifest(
                        manifest(resolver=resolver, target=CFG_DEPS)
                    ),
                    [],
                )

    def test_no_cfg_dependencies_needs_no_resolver(self):
        self.assertEqual(lint.validate_manifest(manifest()), [])

    def test_plain_target_triple_dependencies_are_not_cfg_tables(self):
        target = {"x86_64-pc-windows-msvc": {"dependencies": {"winapi": "0.3"}}}
        self.assertEqual(lint.validate_manifest(manifest(target=target)), [])

    def test_dev_and_build_dependency_tables_count(self):
        for table in ("dev-dependencies", "build-dependencies"):
            with self.subTest(table=table):
                target = {"cfg(unix)": {table: {"libc": "0.2"}}}
                self.assertEqual(
                    len(lint.validate_manifest(manifest(target=target))), 1
                )

    def test_root_package_workspace_is_out_of_scope(self):
        self.assertEqual(
            lint.validate_manifest(manifest(package=True, target=CFG_DEPS)), []
        )

    def test_invalid_resolver_is_flagged(self):
        findings = lint.validate_manifest(manifest(resolver="4", target=CFG_DEPS))
        self.assertEqual(len(findings), 1)
        self.assertIn("workspace.resolver", findings[0])

    def test_toml_text_round_trip(self):
        text = """
[workspace]
members = ["crates/*"]

[target.'cfg(windows)'.dependencies]
winapi = "0.3"
"""
        self.assertEqual(len(lint.validate_toml(text)), 1)


if __name__ == "__main__":
    unittest.main()
