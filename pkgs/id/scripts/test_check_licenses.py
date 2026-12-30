#!/usr/bin/env python3
"""Unit tests for pkgs/id/scripts/check_licenses.py (stdlib unittest)."""

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "check_licenses.py"

SPEC = importlib.util.spec_from_file_location("check_licenses", SCRIPT)
MOD = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MOD)


def valid_notice(**overrides):
    base = {
        "schema": "id.license-notice/v1",
        "systemId": "wasm4",
        "component": "example-runtime",
        "spdx": "MIT",
        "upstreamUrl": "https://example.org/runtime",
        "revision": "abc123456789",
        "licenseText": "MIT License\n\nPermission is hereby granted...",
        "attribution": "Copyright Example Authors",
        "evidence": "Verified LICENSE file in upstream commit abc123456789.",
        "commercialUse": True,
        "copyleftFamily": "none",
    }
    base.update(overrides)
    return base


class CheckLicensesTests(unittest.TestCase):
    def test_valid_permissive_and_compound_spdx_accepted(self):
        # Oracle: every allowlisted permissive/PD/CC-BY SPDX expression passes.
        for spdx in (
            "CC0-1.0",
            "0BSD",
            "MIT",
            "MIT-0",
            "Expat",
            "ISC",
            "BSD-2-Clause",
            "BSD-3-Clause",
            "BSD-3-Clause-Clear",
            "Apache-2.0",
            "Zlib",
            "Unlicense",
            "BlueOak-1.0.0",
            "CC-BY-4.0",
            "CC-BY-3.0",
            "MIT OR Apache-2.0",
            "(MIT AND BSD-3-Clause) OR Apache-2.0",
        ):
            rec = MOD.validate_notice(valid_notice(spdx=spdx), f"{spdx}.json")
            self.assertEqual(rec["spdx"], spdx)

    def test_noncommercial_variants_hard_rejected(self):
        # Oracle (#31678 C3 / #31691 C2): ANY NonCommercial token anywhere
        # (including case variants and inside OR/AND) is rejected.
        for spdx in (
            "CC-BY-NC-4.0",
            "CC-BY-NC-SA-4.0",
            "CC-BY-NC-ND-4.0",
            "cc-by-nc-3.0",
            "CC-BY-NC-4.0 OR MIT",
            "MIT AND CC-BY-NC-4.0",
        ):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {spdx}"):
                MOD.validate_notice(valid_notice(spdx=spdx), "nc.json")

    def test_gpl_and_restricted_families_hard_rejected(self):
        # Oracle (#31678 C3): GPL, LGPL, AGPL, SSPL, BUSL, CommonsClause,
        # proprietary, unlicensed, and unknown fail closed everywhere.
        for spdx in (
            "GPL-2.0-only",
            "GPL-3.0-or-later",
            "GPL-3.0+",
            "LGPL-2.1",
            "LGPL-3.0-only",
            "AGPL-3.0",
            "AGPL-3.0-only",
            "SSPL-1.0",
            "BUSL-1.1",
            "Apache-2.0 AND CommonsClause",
            "MIT AND GPL-3.0",
            "GPL-2.0-only OR MIT",
            "LicenseRef-Proprietary",
            "LicenseRef-Unlicensed",
            "LicenseRef-Unknown",
        ):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {spdx}"):
                MOD.validate_notice(valid_notice(spdx=spdx), "gpl.json")

    def test_mpl2_requires_weak_mpl2_and_source_offer(self):
        # Oracle: MPL-2.0 requires copyleftFamily='weak-mpl2' plus non-empty
        # sourceOfferUrl or correspondingSourceNote.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(spdx="MPL-2.0", copyleftFamily="none"), "mpl.json")
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(spdx="MPL-2.0", copyleftFamily="weak-mpl2"),
                "mpl.json",
            )
        ok_note = MOD.validate_notice(
            valid_notice(
                spdx="MPL-2.0",
                copyleftFamily="weak-mpl2",
                correspondingSourceNote="Unmodified upstream source available via pinned commit.",
            ),
            "mpl.json",
        )
        self.assertEqual(ok_note["copyleftFamily"], "weak-mpl2")

        ok_url = MOD.validate_notice(
            valid_notice(
                spdx="MPL-2.0",
                copyleftFamily="weak-mpl2",
                sourceOfferUrl="https://example.org/source.tar.gz",
            ),
            "mpl.json",
        )
        self.assertEqual(ok_url["sourceOfferUrl"], "https://example.org/source.tar.gz")

    def test_cc_by_sa_requires_weak_cc_by_sa_family(self):
        # Oracle: CC-BY-SA-4.0 must declare copyleftFamily='weak-cc-by-sa'.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(spdx="CC-BY-SA-4.0", copyleftFamily="none"),
                "sa.json",
            )
        ok = MOD.validate_notice(
            valid_notice(spdx="CC-BY-SA-4.0", copyleftFamily="weak-cc-by-sa"),
            "sa.json",
        )
        self.assertEqual(ok["copyleftFamily"], "weak-cc-by-sa")

    def test_missing_fields_and_non_commercial_flag_rejected(self):
        # Oracle: omitting any required field, empty licenseText, or setting
        # commercialUse=False is rejected.
        for field in MOD.REQUIRED_FIELDS:
            doc = valid_notice()
            del doc[field]
            with self.assertRaises(MOD.PolicyError, msg=f"missing {field}"):
                MOD.validate_notice(doc, "missing.json")
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(commercialUse=False), "ncflag.json")
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(licenseText="   "), "notext.json")

    def test_license_file_escape_rejected(self):
        # Oracle: licenseFile must resolve inside repo_root.
        doc = valid_notice()
        del doc["licenseText"]
        doc["licenseFile"] = "../../../../etc/passwd"
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(doc, "escape.json")

    def test_strict_cli_argument_contract_exit_2(self):
        # Oracle (#3352): missing mode, conflicting modes, unknown flags,
        # abbreviated flags, and stray positionals exit 2 before doing work.
        for bad_args in (
            [],
            ["--check", "--write-notices"],
            ["--unknown-flag"],
            ["--ch"],
            ["--check", "extra-positional"],
        ):
            res = subprocess.run(
                [sys.executable, "-B", str(SCRIPT), *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 2, msg=f"args={bad_args}, out={res.stderr}")

    def test_deterministic_sorting_write_and_check_drift_detection(self):
        # Oracle: THIRD_PARTY_NOTICES.md is sorted deterministically by
        # (systemId, component, spdx), contains full licenseText + SHA-256
        # footer, and --check catches byte-for-byte drift with exit 1.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            notices = tmp_path / "notices"
            notices.mkdir()
            (notices / "z.json").write_text(
                json.dumps(valid_notice(systemId="wasm4", component="zeta", spdx="MIT")),
                encoding="utf-8",
            )
            (notices / "a.json").write_text(
                json.dumps(valid_notice(systemId="chip8", component="alpha", spdx="0BSD")),
                encoding="utf-8",
            )
            out_md = tmp_path / "THIRD_PARTY_NOTICES.md"

            write_res = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(SCRIPT),
                    "--write-notices",
                    "--notices-dir",
                    str(notices),
                    "--output",
                    str(out_md),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(write_res.returncode, 0, msg=write_res.stderr)
            content = out_md.read_text(encoding="utf-8")
            self.assertLess(content.index("## chip8 — alpha"), content.index("## wasm4 — zeta"))
            self.assertIn("Integrity SHA-256:", content)

            check_ok = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(SCRIPT),
                    "--check",
                    "--notices-dir",
                    str(notices),
                    "--output",
                    str(out_md),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(check_ok.returncode, 0, msg=check_ok.stderr)

            # Mutate output -> --check must exit 1.
            out_md.write_text(content + "\nTAMPERED\n", encoding="utf-8")
            check_drift = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(SCRIPT),
                    "--check",
                    "--notices-dir",
                    str(notices),
                    "--output",
                    str(out_md),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(check_drift.returncode, 1)
            self.assertIn("stale", check_drift.stderr)

    def test_duplicate_system_component_pair_rejected(self):
        # Oracle: no two notice files may share the same (systemId, component).
        with tempfile.TemporaryDirectory() as tmp:
            notices = Path(tmp)
            (notices / "first.json").write_text(
                json.dumps(valid_notice(systemId="wasm4", component="dup")),
                encoding="utf-8",
            )
            (notices / "second.json").write_text(
                json.dumps(valid_notice(systemId="wasm4", component="dup")),
                encoding="utf-8",
            )
            _, errors = MOD.load_and_validate_notices(notices)
            self.assertTrue(any("duplicate (systemId, component)" in e for e in errors))

    def test_dual_mpl2_and_cc_by_sa_requires_both_obligations(self):
        # Oracle: MPL-2.0 AND CC-BY-SA-4.0 enforces both MPL source evidence
        # and CC-BY-SA share-alike acknowledgment independently.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(
                    spdx="MPL-2.0 AND CC-BY-SA-4.0",
                    copyleftFamily="weak-mpl2",
                    sourceOfferUrl="https://example.org/source.tar.gz",
                ),
                "dual-missing-sa.json",
            )
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(
                    spdx="MPL-2.0 AND CC-BY-SA-4.0",
                    copyleftFamily="weak-cc-by-sa",
                    evidence="CC-BY-SA assets included.",
                ),
                "dual-missing-mpl-source.json",
            )
        ok = MOD.validate_notice(
            valid_notice(
                spdx="MPL-2.0 AND CC-BY-SA-4.0",
                copyleftFamily="weak-mpl2",
                sourceOfferUrl="https://example.org/source.tar.gz",
                evidence="MPL-2.0 source and CC-BY-SA-4.0 share-alike compliance verified.",
            ),
            "dual-ok.json",
        )
        self.assertEqual(ok["copyleftFamily"], "weak-mpl2")

    def test_inline_license_text_with_traversing_license_file_rejected(self):
        # Oracle: co-present licenseFile is always validated against repo_root.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(
                    licenseText="MIT License text",
                    licenseFile="../../../../etc/passwd",
                ),
                "sneaky.json",
            )

    def test_empty_output_cli_argument_exits_2(self):
        # Oracle (#3352): empty --output "" is a CLI usage error (exit 2).
        for mode in ("--check", "--write-notices"):
            res = subprocess.run(
                [sys.executable, "-B", str(SCRIPT), mode, "--output", ""],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 2, msg=res.stderr)

    def test_markdown_fence_expands_around_inner_triple_backticks(self):
        # Oracle: CommonMark fenced code block must use a fence longer than
        # any backtick sequence contained inside licenseText.
        rec = MOD.validate_notice(
            valid_notice(licenseText="Header\n```\ninside\n```\nFooter"),
            "fence.json",
        )
        rendered = MOD.render_third_party_notices([rec])
        self.assertIn("````text\nHeader\n```\ninside\n```\nFooter\n````", rendered)

    def test_share_alike_note_is_rendered(self):
        # Oracle: shareAlikeNote provided on a CC-BY-SA / dual notice must appear
        # verbatim in rendered THIRD_PARTY_NOTICES.md.
        rec = MOD.validate_notice(
            valid_notice(
                spdx="MPL-2.0 AND CC-BY-SA-4.0",
                copyleftFamily="weak-mpl2",
                sourceOfferUrl="https://example.org/source.tar.gz",
                shareAlikeNote="Icon set adaptations remain under CC-BY-SA-4.0.",
            ),
            "dual-sa-note.json",
        )
        rendered = MOD.render_third_party_notices([rec])
        self.assertIn(
            "- **Share-alike note:** Icon set adaptations remain under CC-BY-SA-4.0.",
            rendered,
        )

    def test_binary_license_file_raises_policy_error(self):
        # Oracle: non-UTF-8 licenseFile must convert UnicodeDecodeError into PolicyError.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LICENSE.bin").write_bytes(b"\xff\xfe\x00\x80")
            doc = valid_notice(licenseFile="LICENSE.bin")
            del doc["licenseText"]
            with self.assertRaises(MOD.PolicyError):
                MOD.validate_notice(doc, "binary.json", repo_root=root)

    def test_upstream_url_scheme_and_header_newline_injection_rejected(self):
        # Oracle: upstreamUrl must be http/https and single-line header fields
        # must reject newlines/control characters to prevent Markdown injection.
        for bad_url in ("javascript:alert(1)", "ftp://example.org/file", "not-a-url"):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {bad_url}"):
                MOD.validate_notice(valid_notice(upstreamUrl=bad_url), "badurl.json")
        for field in ("systemId", "component", "spdx", "attribution"):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject newline in {field}"):
                MOD.validate_notice(valid_notice(**{field: "safe\n## Injected"}), "inject.json")

    def test_classify_license_state_all_four_states_and_forbidden(self):
        # Oracle (#22366/#22367): classify_license_state distinguishes declared,
        # detected, disagreement, and unknown while hard-rejecting forbidden tokens.
        self.assertEqual(MOD.classify_license_state(None, None), "unknown")
        self.assertEqual(MOD.classify_license_state("", "NOASSERTION"), "unknown")
        self.assertEqual(MOD.classify_license_state("MIT", None), "declared")
        self.assertEqual(MOD.classify_license_state("MIT", "NOASSERTION"), "declared")
        self.assertEqual(MOD.classify_license_state(None, "BSD-2-Clause"), "detected")
        self.assertEqual(MOD.classify_license_state("", "Apache-2.0"), "detected")
        self.assertEqual(MOD.classify_license_state("MIT", "MIT"), "declared")
        self.assertEqual(
            MOD.classify_license_state("MIT OR Apache-2.0", "Apache-2.0 OR MIT"),
            "declared",
        )
        self.assertEqual(MOD.classify_license_state("MIT", "Apache-2.0"), "disagreement")
        for pair in (
            ("GPL-3.0-only", None),
            (None, "CC-BY-NC-4.0"),
            ("MIT", "LGPL-2.1"),
            ("LicenseRef-Unknown", "MIT"),
        ):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {pair}"):
                MOD.classify_license_state(*pair)

    def test_validate_notice_license_state_shipping_gate(self):
        # Oracle (#22366/#22367): declared/detected pass (omitted defaults to declared);
        # disagreement, unknown, and invalid values fail closed.
        default_rec = MOD.validate_notice(valid_notice(), "default.json")
        self.assertEqual(default_rec["licenseState"], "declared")
        for ok_state in ("declared", "detected"):
            rec = MOD.validate_notice(valid_notice(licenseState=ok_state), f"{ok_state}.json")
            self.assertEqual(rec["licenseState"], ok_state)
        for bad_state in ("disagreement", "unknown", "pending", 123):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {bad_state!r}"):
                MOD.validate_notice(valid_notice(licenseState=bad_state), "badstate.json")

        # Optional provenance fields validated when present.
        prov_rec = MOD.validate_notice(
            valid_notice(
                licenseState="declared",
                declaredSpdx="MIT",
                detectedSpdx="NOASSERTION",
                supersededDetections=[{"detectedSpdx": "NOASSERTION", "reason": "verified LICENSE"}],
            ),
            "prov.json",
        )
        self.assertEqual(prov_rec["licenseState"], "declared")
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(detectedSpdx="GPL-3.0"), "bad-det.json")
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(supersededDetections="not-a-list"), "bad-sup.json")

    def test_validate_notice_vendor_url_and_revision_commit_sha_enforced(self):
        # Oracle: vendorUrl requires 40-char lowercase hex commit SHA matching vendorRevision;
        # branch/tag refs, mismatches, and missing vendorRevision fail closed.
        sha = "761e3ffc63f43e6a849e80714122feff2afca208"
        other_sha = "0123456789abcdef0123456789abcdef01234567"
        ok_url = f"https://github.com/developing-today-vendored/chip8Archive/tree/{sha}"
        rec = MOD.validate_notice(
            valid_notice(vendorUrl=ok_url, vendorRevision=sha),
            "vendor-ok.json",
        )
        self.assertEqual(rec["vendorUrl"], ok_url)
        self.assertEqual(rec["vendorRevision"], sha)

        # Render places Vendor mirror directly below Upstream/Revision.
        rendered = MOD.render_third_party_notices([rec])
        self.assertIn(
            f"- **Upstream:** {rec['upstreamUrl']}\n"
            f"- **Revision:** `{rec['revision']}`\n"
            f"- **Vendor mirror:** {ok_url}\n"
            f"- **Vendor revision:** `{sha}`\n",
            rendered,
        )

        # Missing vendorRevision with vendorUrl fails.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(valid_notice(vendorUrl=ok_url), "missing-vrev.json")
        # Mismatched SHA fails.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(vendorUrl=ok_url, vendorRevision=other_sha),
                "mismatch-sha.json",
            )
        # Branch/tag URLs fail.
        for bad_vendor_url in (
            "https://github.com/developing-today-vendored/chip8Archive/tree/main",
            "https://github.com/developing-today-vendored/chip8Archive/tree/master",
            "https://github.com/developing-today-vendored/chip8Archive/blob/HEAD/README.md",
            f"https://github.com/developing-today-vendored/chip8Archive/refs/heads/{sha}",
            f"https://github.com/developing-today-vendored/chip8Archive/refs/tags/{sha}",
            "https://github.com/developing-today-vendored/chip8Archive/tree/v1.0.0",
        ):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {bad_vendor_url}"):
                MOD.validate_notice(
                    valid_notice(vendorUrl=bad_vendor_url, vendorRevision=sha),
                    "bad-vurl.json",
                )
        # Short/non-hex vendorRevision fails.
        for bad_rev in ("main", "761e3ffc", "761E3FFC63F43E6A849E80714122FEFF2AFCA208"):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {bad_rev}"):
                MOD.validate_notice(valid_notice(vendorRevision=bad_rev), "bad-vrev.json")

    def test_tier5_classify_license_state_preserves_and_vs_or_semantics(self):
        # Oracle (Tier 5 #2): AND vs OR compounds have different legal obligations;
        # commutative reorderings agree, while OR vs AND must classify as disagreement.
        self.assertEqual(
            MOD.classify_license_state("MIT OR MPL-2.0", "MIT AND MPL-2.0"),
            "disagreement",
        )
        self.assertEqual(
            MOD.classify_license_state("MIT AND Apache-2.0", "MIT OR Apache-2.0"),
            "disagreement",
        )
        self.assertEqual(
            MOD.classify_license_state("MIT OR Apache-2.0", "Apache-2.0 OR MIT"),
            "declared",
        )
        self.assertEqual(
            MOD.classify_license_state("(MIT AND Zlib) OR Apache-2.0", "Apache-2.0 OR (Zlib AND MIT)"),
            "declared",
        )

    def test_tier5_validate_notice_enforces_declared_detected_consistency_and_url_hardening(self):
        # Oracle (Tier 5 #2 & #3): validate_notice rejects conflicting declaredSpdx/detectedSpdx
        # even if licenseState='declared', rejects anchored-ref bypasses and userinfo in URLs,
        # and rejects newlines/control chars in upstreamUrl and revision.
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(declaredSpdx="MIT", detectedSpdx="Apache-2.0", licenseState="declared"),
                "conflict.json",
            )
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(declaredSpdx="MIT OR MPL-2.0", detectedSpdx="MIT AND MPL-2.0", licenseState="declared"),
                "and-or-conflict.json",
            )
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(declaredSpdx="NOASSERTION", detectedSpdx="MIT", licenseState="declared"),
                "state-mismatch.json",
            )

        sha = "a" * 40
        for bad_url in (
            f"https://github.com/org/repo/tree/v1.0.0/{sha}",
            f"https://github.com/org/repo/tree/develop/{sha}",
            f"https://user:pass@github.com/org/repo/tree/{sha}",
            f"https://raw.githubusercontent.com/org/repo/main/{sha}/file.ch8",
            f"https://github.com/org/repo/tree/{sha}/../../tree/develop",
            f"https://github.com/org/repo/tree/{sha}/%2e%2e/%2e%2e/tree/develop",
            f"https://github.com/org/repo/tree/{sha}/%252e%252e/tree/develop",
            f"https://raw.githubusercontent.com/org/repo/{sha}/../../develop/rom.ch8",
            f"https://github.com./org/repo/tree/develop/{sha}",
            f"https://raw.githubusercontent.com./org/repo/develop/{sha}/rom.ch8",
        ):
            with self.assertRaises(MOD.PolicyError, msg=f"should reject {bad_url}"):
                MOD.validate_commit_pinned_url(bad_url, sha, "vendorUrl", "tier5")

        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(upstreamUrl="https://github.com/org/repo\nInjected: yes"),
                "nl-url.json",
            )
        with self.assertRaises(MOD.PolicyError):
            MOD.validate_notice(
                valid_notice(revision="abc123\nInjected"),
                "nl-rev.json",
            )


if __name__ == "__main__":
    unittest.main()
