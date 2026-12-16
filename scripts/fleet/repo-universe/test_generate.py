#!/usr/bin/env python3
"""Tests for the repo-universe generator (#1650).

Covers the packet's three named tests:
- overrides survival: a hand edit in the artifact's overrides section
  is still present (and applied) after regeneration;
- idempotence: two consecutive runs on unchanged inputs produce
  byte-identical output;
- coverage: the four fleet repos and the four side repos named in
  #1511/#1650 are present and class `owned`.
"""

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
GENERATE = HERE / "generate.py"

FLEET_AND_SIDE = [
    "developing-today/code",
    "developing-today/opencode",
    "developing-today/openchamber",
    "dezren39/nix",
    "dezren39/hatch",
    "dezren39/hatch-personal",
    "developing-today/hardware-doc",
    "developing-today/opencode-auto-continue",
]


def repo(name: str, fork: bool = False) -> dict:
    return {"full_name": name, "html_url": f"https://github.com/{name}", "fork": fork}


ORG = [repo(n) for n in FLEET_AND_SIDE if n.startswith("developing-today/")]
ORG.append(repo("developing-today/some-fork", fork=True))
USER = [repo(n) for n in FLEET_AND_SIDE if n.startswith("dezren39/")]
USER.append(repo("dezren39/scratch"))

# The developing-today-forks org capture (#5615): opencode and
# openchamber moved there on 2026-11-04 and are GitHub forks;
# some-tool is a forks-org-owned non-fork repo.
FORKS_ORG = [
    repo("developing-today-forks/opencode", fork=True),
    repo("developing-today-forks/openchamber", fork=True),
    repo("developing-today-forks/some-tool"),
]

CENSUS = """# All-repos census — fixture

| /home/user/git/code | https://github.com/developing-today/code.git | main |
| /home/user/roc | https://github.com/roc-lang/roc | main |
| /home/user/repo-archive/hardware-doc/devices/m5stack/source-snapshots/M5GFX | https://github.com/m5stack/M5GFX.git | master |
| /home/user/repo-archive/hardware-doc/software/crosspoint/source-snapshots/crosspoint-reader | https://github.com/crosspoint-reader/crosspoint-reader.git | develop |
| /home/user/private-side | https://github.com/dezren39/private-side.git | main |
"""


class GenerateTest(unittest.TestCase):
    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())
        (self.dir / "org.json").write_text(json.dumps(ORG))
        (self.dir / "forks-org.json").write_text(json.dumps(FORKS_ORG))
        (self.dir / "user.json").write_text(json.dumps(USER))
        (self.dir / "census.md").write_text(CENSUS)
        self.out = self.dir / "repo-universe.yaml"

    def run_gen(self) -> str:
        subprocess.run(
            [
                sys.executable,
                str(GENERATE),
                "--org-json",
                str(self.dir / "org.json"),
                "--forks-org-json",
                str(self.dir / "forks-org.json"),
                "--user-json",
                str(self.dir / "user.json"),
                "--census",
                str(self.dir / "census.md"),
                "--census-label",
                "fixture census",
                "--output",
                str(self.out),
            ],
            check=True,
            capture_output=True,
            text=True,
        )
        return self.out.read_text()

    def test_multipage_capture_files_decode(self) -> None:
        # Captures taken with the documented `gh api --paginate`
        # commands hold one JSON array per page concatenated; the
        # generator must decode every page, not just the first.
        (self.dir / "org.json").write_text(
            json.dumps(ORG[:2]) + "\n" + json.dumps(ORG[2:])
        )
        (self.dir / "user.json").write_text(json.dumps(USER[:1]) + json.dumps(USER[1:]))
        out = self.run_gen()
        for name in FLEET_AND_SIDE:
            self.assertIn(name, out)

    def test_live_refuses_wrong_authenticated_account(self) -> None:
        # --live enumerates user/repos?affiliation=owner, i.e. the
        # AUTHENTICATED account's repos. Run as anyone but dezren39 it
        # must fail before writing, never overwrite the artifact with
        # the wrong universe.
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gen)

        def fake_run(cmd, **kwargs):
            if "--paginate" in cmd:
                return subprocess.CompletedProcess(cmd, 0, stdout="[]", stderr="")
            return subprocess.CompletedProcess(
                cmd, 0, stdout=json.dumps({"login": "some-collaborator"}), stderr=""
            )

        live_out = self.dir / "live-out.yaml"
        with mock.patch.object(gen.subprocess, "run", side_effect=fake_run):
            with self.assertRaises(SystemExit):
                gen.main(
                    [
                        "--live",
                        "--census",
                        str(self.dir / "census.md"),
                        "--output",
                        str(live_out),
                    ]
                )
        self.assertFalse(live_out.exists())

    def test_forks_org_repos_are_enumerated(self) -> None:
        # #5615: the forks-org capture is merged before classification,
        # so forks-org repos land in the artifact from the GitHub
        # enumeration itself, not via census or overrides.
        artifact = self.run_gen()
        self.assertIn(
            "- name: developing-today-forks/some-tool\n"
            "    url: https://github.com/developing-today-forks/some-tool\n"
            "    class: owned\n    watch: issues\n    sources: [github]",
            artifact,
        )
        self.assertIn(
            "- name: developing-today-forks/opencode\n"
            "    url: https://github.com/developing-today-forks/opencode\n"
            "    class: fork\n    watch: inventory-only\n    sources: [github]",
            artifact,
        )
        self.assertIn(
            "- name: developing-today-forks/openchamber\n"
            "    url: https://github.com/developing-today-forks/openchamber\n"
            "    class: fork\n    watch: inventory-only\n    sources: [github]",
            artifact,
        )

    def test_live_fetches_both_orgs(self) -> None:
        # --live must enumerate orgs/developing-today-forks/repos
        # alongside orgs/developing-today/repos (#5615) and merge the
        # captures before classification.
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gen)
        requested: list[str] = []

        def fake_run(cmd, **kwargs):
            if "--paginate" in cmd:
                endpoint = cmd[-1]
                requested.append(endpoint)
                if "developing-today-forks" in endpoint:
                    payload = FORKS_ORG
                elif "user/repos" in endpoint:
                    payload = USER
                else:
                    payload = ORG
                return subprocess.CompletedProcess(
                    cmd, 0, stdout=json.dumps(payload), stderr=""
                )
            return subprocess.CompletedProcess(
                cmd, 0, stdout=json.dumps({"login": "dezren39"}), stderr=""
            )

        live_out = self.dir / "live-out.yaml"
        with mock.patch.object(gen.subprocess, "run", side_effect=fake_run):
            rc = gen.main(
                [
                    "--live",
                    "--census",
                    str(self.dir / "census.md"),
                    "--output",
                    str(live_out),
                ]
            )
        self.assertEqual(rc, 0)
        self.assertTrue(
            any(e.startswith("orgs/developing-today/repos") for e in requested),
            f"developing-today org not enumerated: {requested}",
        )
        self.assertTrue(
            any(e.startswith("orgs/developing-today-forks/repos") for e in requested),
            f"developing-today-forks org not enumerated: {requested}",
        )
        out = live_out.read_text()
        self.assertIn("developing-today-forks/some-tool", out)
        self.assertIn("developing-today-forks/opencode", out)

    def run_gen_omitting(self, *omit: str) -> subprocess.CompletedProcess:
        captures = {
            "--org-json": "org.json",
            "--forks-org-json": "forks-org.json",
            "--user-json": "user.json",
        }
        argv = [sys.executable, str(GENERATE)]
        for flag, filename in captures.items():
            if flag not in omit:
                argv += [flag, str(self.dir / filename)]
        argv += [
            "--census",
            str(self.dir / "census.md"),
            "--output",
            str(self.out),
        ]
        return subprocess.run(argv, capture_output=True, text=True)

    def test_offline_mode_requires_both_captures(self) -> None:
        # Omitting a capture without --live must fail, not silently
        # regenerate with that source emptied (deleting every
        # GitHub-only repo from the omitted source).
        proc = self.run_gen_omitting("--forks-org-json", "--user-json")
        self.assertNotEqual(proc.returncode, 0)
        self.assertFalse(self.out.exists())

    def test_offline_mode_requires_each_capture_singly(self) -> None:
        # Each capture omitted on its own must fail, name the missing
        # flag, and write no output (#6612: omitting only
        # --forks-org-json used to exit 0 with the whole forks org
        # silently dropped from the artifact).
        for flag in ("--org-json", "--forks-org-json", "--user-json"):
            with self.subTest(flag=flag):
                proc = self.run_gen_omitting(flag)
                self.assertNotEqual(proc.returncode, 0)
                self.assertIn(flag, proc.stderr)
                self.assertFalse(self.out.exists())

    def run_gen_raw(self) -> subprocess.CompletedProcess:
        return subprocess.run(
            [
                sys.executable,
                str(GENERATE),
                "--org-json",
                str(self.dir / "org.json"),
                "--forks-org-json",
                str(self.dir / "forks-org.json"),
                "--user-json",
                str(self.dir / "user.json"),
                "--census",
                str(self.dir / "census.md"),
                "--census-label",
                "fixture census",
                "--output",
                str(self.out),
            ],
            capture_output=True,
            text=True,
        )

    def assert_wrong_shape_fails_named(self, proc: subprocess.CompletedProcess) -> None:
        # #6716: a wrong-shape entry must fail with a clear error
        # naming the capture source and the entry — no bare
        # TypeError/KeyError traceback, and no artifact written.
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("org.json", proc.stderr)
        self.assertNotIn("Traceback", proc.stderr)
        self.assertNotIn("TypeError", proc.stderr)
        self.assertNotIn("KeyError", proc.stderr)
        self.assertFalse(self.out.exists())

    def test_non_dict_entry_in_page_array_fails_named(self) -> None:
        (self.dir / "org.json").write_text(json.dumps(ORG + ["oops"]))
        self.assert_wrong_shape_fails_named(self.run_gen_raw())

    def test_dict_page_without_full_name_fails_named(self) -> None:
        # A saved API error page concatenated after a valid page: the
        # object document is an entry with no full_name.
        (self.dir / "org.json").write_text(
            json.dumps(ORG) + "\n" + json.dumps({"message": "API rate limit exceeded"})
        )
        proc = self.run_gen_raw()
        self.assert_wrong_shape_fails_named(proc)
        self.assertIn("full_name", proc.stderr)

    def test_null_entry_fails_named(self) -> None:
        (self.dir / "org.json").write_text(json.dumps(ORG + [None]))
        self.assert_wrong_shape_fails_named(self.run_gen_raw())

    def test_consumers_validate_entries_directly(self) -> None:
        # build/merge_repos validate entries that never passed
        # through decode_pages, so a direct caller gets the named
        # error instead of a bare KeyError/TypeError (#6716).
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gen)
        with self.assertRaises(ValueError):
            gen.merge_repos([{"name": "no-full-name"}])
        with self.assertRaises(ValueError):
            gen.build([{"name": "no-full-name"}], [], CENSUS, "label", {})
        with self.assertRaises(ValueError):
            gen.build([], ["oops"], CENSUS, "label", {})
        with self.assertRaises(ValueError):
            gen.decode_pages(json.dumps([{"full_name": "a/b"}, None]), source="cap X")

    def test_field_level_wrong_shapes_fail_named(self) -> None:
        # #6814: fields inside an object entry are validated at the
        # same gate — a malformed full_name, a non-string or
        # newline-bearing html_url, or a string "false" fork must be
        # a named ValueError, not a corrupt artifact or a silently
        # un-watched repo.
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gen)
        good = {"full_name": "developing-today/code"}
        bad_entries = [
            {"full_name": ""},
            {"full_name": "noslash"},
            {"full_name": "a/b\n  - name: evil/injected"},
            {"full_name": "/leading"},
            {**good, "html_url": 12345},
            {**good, "html_url": ["x", "y"]},
            {**good, "html_url": "https://example.com\n  - name: evil/injected"},
            {**good, "fork": "false"},
            {**good, "fork": 0},
        ]
        for entry in bad_entries:
            with self.assertRaises(ValueError, msg=f"entry accepted: {entry!r}"):
                gen.decode_pages(json.dumps([entry]), source="cap Y")
        # Control: well-formed fields, and absent html_url/fork,
        # pass exactly as before.
        self.assertEqual(
            gen.decode_pages(json.dumps([repo("a/b", fork=True)])),
            [repo("a/b", fork=True)],
        )
        self.assertEqual(gen.decode_pages(json.dumps([good])), [good])

    def test_newline_full_name_capture_fails_named_end_to_end(self) -> None:
        (self.dir / "org.json").write_text(
            json.dumps(
                ORG
                + [
                    {
                        "full_name": "a/b\n  - name: evil/injected",
                        "html_url": "https://github.com/a/b",
                        "fork": False,
                    }
                ]
            )
        )
        proc = self.run_gen_raw()
        self.assert_wrong_shape_fails_named(proc)
        self.assertIn("full_name", proc.stderr)

    def test_idempotent_zero_diff_on_unchanged_inputs(self) -> None:
        first = self.run_gen()
        second = self.run_gen()
        self.assertEqual(first, second)

    def test_overrides_survive_regeneration(self) -> None:
        self.run_gen()
        edited = self.out.read_text().replace(
            "overrides:\n  {}",
            "overrides:\n  roc-lang/roc:\n    class: upstream-dependency\n    watch: issues",
        )
        self.assertNotEqual(edited, self.out.read_text())
        self.out.write_text(edited)
        regenerated = self.run_gen()
        # The override block survives verbatim...
        self.assertIn(
            "  roc-lang/roc:\n    class: upstream-dependency\n    watch: issues",
            regenerated,
        )
        # ...and is applied to the entry.
        self.assertIn(
            "- name: roc-lang/roc\n    url: https://github.com/roc-lang/roc\n"
            "    class: upstream-dependency\n    watch: issues",
            regenerated,
        )
        # And regeneration with the override is itself idempotent.
        self.assertEqual(regenerated, self.run_gen())

    def test_coverage_fleet_and_side_repos_are_owned(self) -> None:
        artifact = self.run_gen()
        for name in FLEET_AND_SIDE:
            self.assertIn(
                f"- name: {name}\n    url: https://github.com/{name}\n"
                f"    class: owned\n    watch: issues",
                artifact,
                f"{name} must be present and owned",
            )

    def test_override_class_change_moves_the_watch_default(self) -> None:
        self.run_gen()
        edited = self.out.read_text().replace(
            "overrides:\n  {}",
            "overrides:\n  developing-today/some-fork:\n    class: owned",
        )
        self.out.write_text(edited)
        regenerated = self.run_gen()
        self.assertIn(
            "- name: developing-today/some-fork\n    url: https://github.com/developing-today/some-fork\n"
            "    class: owned\n    watch: issues",
            regenerated,
        )

    def test_classification(self) -> None:
        artifact = self.run_gen()
        self.assertIn(
            "- name: developing-today/some-fork\n    url: https://github.com/developing-today/some-fork\n"
            "    class: fork\n    watch: inventory-only",
            artifact,
        )
        self.assertIn(
            "- name: m5stack/M5GFX\n    url: https://github.com/m5stack/M5GFX\n"
            "    class: archive-nested\n    watch: inventory-only",
            artifact,
        )
        self.assertIn(
            "- name: crosspoint-reader/crosspoint-reader\n"
            "    url: https://github.com/crosspoint-reader/crosspoint-reader\n"
            "    class: archive-nested",
            artifact,
        )
        self.assertIn(
            "- name: dezren39/private-side\n    url: https://github.com/dezren39/private-side\n"
            "    class: owned\n    watch: issues",
            artifact,
        )
        self.assertIn(
            "- name: dezren39/private-side\n    url: https://github.com/dezren39/private-side\n"
            "    class: owned\n    watch: issues",
            artifact,
        )
        self.assertIn(
            "- name: roc-lang/roc\n    url: https://github.com/roc-lang/roc\n"
            "    class: upstream-dependency\n    watch: inventory-only",
            artifact,
        )


class BoundaryTests23951(unittest.TestCase):
    """#23951: census-label forging, vacuous empty inventory,
    unreadable inputs, --live/capture-flag ambiguity."""

    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())
        for name in ("org.json", "forks-org.json", "user.json"):
            (self.dir / name).write_text(json.dumps([repo("developing-today/code")]))
        (self.dir / "census.md").write_text(CENSUS)
        self.out = self.dir / "out.yaml"
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def _argv(self, **over):
        argv = [
            "--org-json",
            str(self.dir / "org.json"),
            "--forks-org-json",
            str(self.dir / "forks-org.json"),
            "--user-json",
            str(self.dir / "user.json"),
            "--census",
            str(self.dir / "census.md"),
            "--census-label",
            "fixture census",
            "--output",
            str(self.out),
        ]
        for flag, value in over.items():
            argv[argv.index(flag) + 1] = value
        return argv

    def test_newline_census_label_refused_no_write(self):
        for bad in ("x\nversion: 999\nrepos: []", "", " padded ", "a\tb"):
            rc = self.gen.main(self._argv(**{"--census-label": bad}))
            self.assertEqual(rc, 2, bad)
            self.assertFalse(self.out.exists(), bad)

    def test_empty_captures_refuse_vacuous_inventory(self):
        for name in ("org.json", "forks-org.json", "user.json"):
            (self.dir / name).write_text("[]")
        (self.dir / "census.md").write_text("# no repos here\n")
        self.out.write_text("previous artifact\n")
        self.assertEqual(self.gen.main(self._argv()), 2)
        self.assertEqual(self.out.read_text(), "previous artifact\n")

    def test_missing_inputs_exit_2_not_traceback(self):
        for flag in ("--org-json", "--census"):
            rc = self.gen.main(self._argv(**{flag: str(self.dir / "missing")}))
            self.assertEqual(rc, 2, flag)
            self.assertFalse(self.out.exists(), flag)

    def test_output_is_directory_exit_2(self):
        outdir = self.dir / "outdir"
        outdir.mkdir()
        rc = self.gen.main(self._argv(**{"--output": str(outdir)}))
        self.assertEqual(rc, 2)

    def test_live_with_capture_flags_is_usage_error(self):
        with self.assertRaises(SystemExit) as ctx:
            self.gen.main(["--live"] + self._argv())
        self.assertEqual(ctx.exception.code, 2)
        self.assertFalse(self.out.exists())

    def test_valid_run_still_writes(self):
        self.assertEqual(self.gen.main(self._argv()), 0)
        self.assertIn("- name: developing-today/code", self.out.read_text())


class BoundaryTests23976(unittest.TestCase):
    """#23976: duplicate options last-won; build() emitted overrides
    names/values verbatim."""

    def setUp(self) -> None:
        self.dir = Path(tempfile.mkdtemp())
        for name in ("org.json", "forks-org.json", "user.json"):
            (self.dir / name).write_text(json.dumps([repo("developing-today/code")]))
        (self.dir / "census.md").write_text(CENSUS)
        self.out = self.dir / "out.yaml"
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def _argv(self):
        return BoundaryTests23951._argv(self)

    def test_duplicate_options_and_flag_exit_2_no_write(self):
        for dup in (
            ["--output", str(self.dir / "other.yaml")],
            ["--census", str(self.dir / "census.md")],
            ["--live", "--live"],
        ):
            with self.assertRaises(SystemExit) as ctx:
                self.gen.main(self._argv() + dup)
            self.assertEqual(ctx.exception.code, 2, dup)
            self.assertFalse(self.out.exists(), dup)

    def test_build_rejects_forged_or_bogus_overrides(self):
        org = [repo("developing-today/code")]
        for overrides in (
            {"evil\nversion: 999": {"class": "owned"}},
            {"developing-today/code": {"class": "owned\nrepos: []"}},
            {"developing-today/code": {"class": "bogus"}},
            {"developing-today/code": {"watch": "everything"}},
            {"developing-today/code": {"owner": "evil"}},
            {"not a repo": {"watch": "issues"}},
            {"developing-today/code": "owned"},
        ):
            with self.assertRaises(ValueError, msg=repr(overrides)):
                self.gen.build(org, [], CENSUS, "fixture census", overrides)

    def test_build_still_emits_valid_overrides(self):
        artifact = self.gen.build(
            [repo("developing-today/code")],
            [],
            CENSUS,
            "fixture census",
            {"developing-today/code": {"class": "fork", "watch": "issues"}},
        )
        self.assertIn("  developing-today/code:\n    class: fork", artifact)

    def test_parse_overrides_rejects_duplicates(self):
        text = (
            "overrides:\n  a/b:\n    class: owned\n  a/b:\n    watch: issues\nrepos:\n"
        )
        with self.assertRaises(ValueError):
            self.gen.parse_overrides(text)
        text = "overrides:\n  a/b:\n    class: owned\n    class: fork\nrepos:\n"
        with self.assertRaises(ValueError):
            self.gen.parse_overrides(text)


class CensusNameValidationTests24107(unittest.TestCase):
    """#24107: malformed census owner/name fails closed instead of
    being emitted verbatim into the artifact name/url."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_malformed_census_names_rejected(self):
        for text in (
            "https://github.com/-bad-/.. x",
            "https://github.com/foo/.. x",
            "https://github.com/-foo/bar x",
            "https://github.com/foo-/bar x",
        ):
            with self.assertRaises(ValueError, msg=text):
                self.gen.parse_census(text)

    def test_build_rejects_malformed_census_name(self):
        with self.assertRaises(ValueError):
            self.gen.build([], [], "https://github.com/-bad-/.. x", "lbl", {})

    def test_well_formed_census_name_still_parses(self):
        found = self.gen.parse_census(
            "| /x | https://github.com/acme/widgets.git | main |"
        )
        self.assertEqual(
            found,
            {
                "acme/widgets": {
                    "url": "https://github.com/acme/widgets",
                    "nested": False,
                }
            },
        )


class DuplicateFullNameTests24141(unittest.TestCase):
    """#24141: build() silently last-won duplicate full_name
    entries, flipping fork/class/watch."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_duplicate_full_name_rejected(self):
        owned = repo("acme/widgets")
        fork = repo("acme/widgets", fork=True)
        case_variant = repo("Acme/Widgets", fork=True)
        for org, user in (
            ([owned, fork], []),
            ([], [owned, fork]),
            ([owned, case_variant], []),
        ):
            with self.assertRaises(ValueError, msg=repr((org, user))):
                self.gen.build(org, user, CENSUS, "lbl", {})

    def test_cross_list_overlap_is_org_first_wins(self):
        # Same repo in both captures: org entry wins, the user
        # duplicate cannot flip fork/class (old behaviour: last-won).
        artifact = self.gen.build(
            [repo("acme/widgets")],
            [repo("acme/widgets", fork=True)],
            CENSUS,
            "lbl",
            {},
        )
        self.assertIn(
            "- name: acme/widgets\n    url: https://github.com/acme/widgets"
            "\n    class: owned",
            artifact,
        )

    def test_distinct_repos_still_build(self):
        artifact = self.gen.build(
            [repo("acme/widgets")],
            [repo("acme/gadgets")],
            CENSUS,
            "lbl",
            {},
        )
        self.assertIn("- name: acme/widgets", artifact)
        self.assertIn("- name: acme/gadgets", artifact)


class CensusCaseVariantTests24173(unittest.TestCase):
    """#24173: census/GitHub case-variant names are one repo."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_census_case_variant_merges_into_github_entry(self):
        artifact = self.gen.build(
            [repo("acme/widgets")],
            [],
            "see https://github.com/Acme/Widgets end\n",
            "lbl",
            {},
        )
        self.assertEqual(artifact.count("- name: "), 1)
        self.assertIn("- name: acme/widgets", artifact)
        self.assertIn("sources: [github, census]", artifact)

    def test_parse_census_merges_case_variants(self):
        found = self.gen.parse_census(
            "https://github.com/Acme/Widgets \n"
            "| /x/repo-archive/y | https://github.com/acme/widgets \n"
        )
        self.assertEqual(list(found), ["Acme/Widgets"])
        self.assertTrue(found["Acme/Widgets"]["nested"])

    def test_merge_repos_dedupes_case_variants(self):
        merged = self.gen.merge_repos(
            [repo("acme/widgets")], [repo("Acme/Widgets", fork=True)]
        )
        self.assertEqual([r["full_name"] for r in merged], ["acme/widgets"])
        self.assertFalse(merged[0]["fork"])

    def test_classify_owned_owner_case_insensitive(self):
        self.assertEqual(
            self.gen.classify("Developing-Today/Foo", None, {"nested": False}),
            "owned",
        )


class OverrideCaseTests24174(unittest.TestCase):
    """#24174: case-mismatched overrides apply; case-variant
    duplicate overrides are rejected."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_case_mismatched_override_applies_in_build(self):
        artifact = self.gen.build(
            [repo("acme/widgets")],
            [],
            "",
            "lbl",
            {"Acme/Widgets": {"watch": "inventory-only"}},
        )
        self.assertIn("- name: acme/widgets", artifact)
        self.assertIn("    watch: inventory-only\n    sources:", artifact)

    def test_parse_overrides_rejects_case_variant_duplicate(self):
        with self.assertRaises(ValueError):
            self.gen.parse_overrides(
                "overrides:\n  a/b:\n    watch: issues\n"
                "  A/B:\n    watch: inventory-only\n"
            )

    def test_build_rejects_case_variant_duplicate_overrides(self):
        with self.assertRaises(ValueError):
            self.gen.build(
                [repo("a/b")],
                [],
                "",
                "lbl",
                {"a/b": {"watch": "issues"}, "A/B": {"watch": "inventory-only"}},
            )


class GhTimeoutTests24192(unittest.TestCase):
    """#24192: generate.py's gh calls are timeout-bounded like the
    checker/pull-in siblings, so a hung gh fails instead of hanging
    --live regeneration forever."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_authenticated_login_passes_timeout(self):
        done = subprocess.CompletedProcess([], 0, stdout='{"login": "dezren39"}')
        with mock.patch.object(self.gen.subprocess, "run", return_value=done) as run:
            self.assertEqual(self.gen.authenticated_login(), "dezren39")
        self.assertEqual(run.call_args.kwargs.get("timeout"), 300)

    def test_fetch_live_passes_timeout(self):
        done = subprocess.CompletedProcess([], 0, stdout="[]")
        with mock.patch.object(self.gen.subprocess, "run", return_value=done) as run:
            self.assertEqual(self.gen.fetch_live("orgs/x/repos"), [])
        self.assertEqual(run.call_args.kwargs.get("timeout"), 300)


class ExpectedAccountCaseTests24222(unittest.TestCase):
    """#24222: require_expected_account compares logins
    case-insensitively; a different account still refuses."""

    def setUp(self):
        spec = importlib.util.spec_from_file_location("generate", GENERATE)
        self.gen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.gen)

    def test_case_variant_login_passes(self):
        with mock.patch.object(
            self.gen, "authenticated_login", return_value="DezRen39"
        ):
            self.gen.require_expected_account()  # must not raise

    def test_different_account_still_refused(self):
        with mock.patch.object(
            self.gen, "authenticated_login", return_value="someone-else"
        ):
            with self.assertRaises(SystemExit):
                self.gen.require_expected_account()


if __name__ == "__main__":
    unittest.main()
