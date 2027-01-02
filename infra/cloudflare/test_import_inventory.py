#!/usr/bin/env python3
"""Unit and property-based tests for infra/cloudflare/import_inventory.py.

Every test names its oracle:
  - Strict CLI oracle: operator script argument contract (#3352).
  - Non-destructive oracle: emitted imports.tf never contains destroy/removed/replace.
  - Determinism oracle: permuting live snapshot list orders yields byte-identical output.
  - Ambiguity oracle: duplicate or conflicting live matches always exit 3 without guessing.
  - Repo round-trip oracle: real infra/cloudflare/*.tf files parse cleanly with exact counts.
"""

from __future__ import annotations

import copy
import io
import json
import random
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "import_inventory.py"

sys.path.insert(0, str(HERE))
import import_inventory as inv  # noqa: E402


def _make_full_live_snapshot() -> dict:
    """Build a complete live snapshot matching all real infra/cloudflare/*.tf resources."""
    z_today = "8c2b73848a55fdda0291aabb9fd5d4f5"
    z_com = "6b678e8383852b0c872e87539eea2f2c"
    acct = "234b866b99ce2b142d7963d8d139cbfa"

    dns = [
        # developing.today
        {
            "id": "t-mx10",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "MX",
            "content": "monday.mxrouting.net",
            "priority": 10,
        },
        {
            "id": "t-mx20",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "MX",
            "content": "monday-relay.mxrouting.net",
            "priority": 20,
        },
        {
            "id": "t-spf",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "TXT",
            "content": '"v=spf1 include:mxlogin.com -all"',
        },
        {
            "id": "t-apex",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "AAAA",
            "content": "100::",
        },
        {
            "id": "t-www",
            "zone_id": z_today,
            "name": "www.developing.today",
            "type": "AAAA",
            "content": "100::",
        },
        {
            "id": "t-wild",
            "zone_id": z_today,
            "name": "*.developing.today",
            "type": "AAAA",
            "content": "100::",
        },
        # developing-today.com
        {
            "id": "c-mx10",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "MX",
            "content": "monday.mxrouting.net",
            "priority": 10,
        },
        {
            "id": "c-mx20",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "MX",
            "content": "monday-relay.mxrouting.net",
            "priority": 20,
        },
        {
            "id": "c-spf",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "TXT",
            "content": "v=spf1 include:mxlogin.com -all",
        },
        {
            "id": "c-pcz",
            "zone_id": z_com,
            "name": "_github-pages-challenge-developing-today.zettel.developing-today.com",
            "type": "TXT",
            "content": "cc887eecc305202ad8c44465de9d1a",
        },
        {
            "id": "c-pca",
            "zone_id": z_com,
            "name": "_github-pages-challenge-developing-today.archive.zulip.developing-today.com",
            "type": "TXT",
            "content": "cc748fb6c3246405abb50cbdc1fa9b",
        },
        {
            "id": "c-news",
            "zone_id": z_com,
            "name": "news.developing-today.com",
            "type": "CNAME",
            "content": "dt.smol.pub.",
        },
        {
            "id": "c-static",
            "zone_id": z_com,
            "name": "static.developing-today.com",
            "type": "CNAME",
            "content": "developing-today.github.io",
        },
        {
            "id": "c-zettel",
            "zone_id": z_com,
            "name": "zettel.developing-today.com",
            "type": "CNAME",
            "content": "developing-today.github.io",
        },
        {
            "id": "c-archive",
            "zone_id": z_com,
            "name": "archive.zulip.developing-today.com",
            "type": "CNAME",
            "content": "developing-today.github.io",
        },
        {
            "id": "c-pki",
            "zone_id": z_com,
            "name": "pki.developing-today.com",
            "type": "CNAME",
            "content": "developing-today.github.io",
        },
    ]
    for label in [
        "@",
        "www",
        "code",
        "git",
        "zk",
        "zulip",
        "*",
        "*.code",
        "*.git",
        "*.zk",
        "*.zulip",
    ]:
        fqdn = (
            "developing-today.com" if label == "@" else f"{label}.developing-today.com"
        )
        dns.append(
            {
                "id": f"c-redir-{label}",
                "zone_id": z_com,
                "name": fqdn,
                "type": "AAAA",
                "content": "100::",
            }
        )

    # DNS security completeness (2027-01-02): DMARC + CAA per zone
    dns.append(
        {
            "id": "t-dmarc",
            "zone_id": z_today,
            "name": "_dmarc.developing.today",
            "type": "TXT",
            "content": "v=DMARC1; p=none; adkim=s; aspf=s; rua=mailto:dmarc@developing.today",
        }
    )
    dns.append(
        {
            "id": "t-caa-issue-letsencrypt.org",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issue "letsencrypt.org"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issuewild-letsencrypt.org",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issuewild "letsencrypt.org"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issue-pki.goog",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issue "pki.goog"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issuewild-pki.goog",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issuewild "pki.goog"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issue-digicert.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issue "digicert.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issuewild-digicert.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issuewild "digicert.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issue-ssl.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issue "ssl.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issuewild-ssl.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issuewild "ssl.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issue-comodoca.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issue "comodoca.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-issuewild-comodoca.com",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 issuewild "comodoca.com"',
        }
    )
    dns.append(
        {
            "id": "t-caa-iodef",
            "zone_id": z_today,
            "name": "developing.today",
            "type": "CAA",
            "content": '0 iodef "mailto:dmarc@developing.today"',
        }
    )
    dns.append(
        {
            "id": "c-dmarc",
            "zone_id": z_com,
            "name": "_dmarc.developing-today.com",
            "type": "TXT",
            "content": "v=DMARC1; p=none; adkim=s; aspf=s; rua=mailto:dmarc@developing.today",
        }
    )
    dns.append(
        {
            "id": "c-caa-issue-letsencrypt.org",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issue "letsencrypt.org"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issuewild-letsencrypt.org",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issuewild "letsencrypt.org"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issue-pki.goog",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issue "pki.goog"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issuewild-pki.goog",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issuewild "pki.goog"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issue-digicert.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issue "digicert.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issuewild-digicert.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issuewild "digicert.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issue-ssl.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issue "ssl.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issuewild-ssl.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issuewild "ssl.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issue-comodoca.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issue "comodoca.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-issuewild-comodoca.com",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 issuewild "comodoca.com"',
        }
    )
    dns.append(
        {
            "id": "c-caa-iodef",
            "zone_id": z_com,
            "name": "developing-today.com",
            "type": "CAA",
            "content": '0 iodef "mailto:dmarc@developing.today"',
        }
    )

    return {
        "account_id": acct,
        "zones": [
            {
                "id": z_today,
                "name": "developing.today",
                "account": {"id": acct},
                "type": "full",
            },
            {
                "id": z_com,
                "name": "developing-today.com",
                "account": {"id": acct},
                "type": "full",
            },
        ],
        "dns_records": dns,
        "rulesets": [
            {
                "id": "rs-today-1",
                "zone_id": z_today,
                "kind": "zone",
                "phase": "http_request_dynamic_redirect",
                "name": "developing.today forwarding (Porkbun parity, pki carved out)",
            },
            {
                "id": "rs-com-1",
                "zone_id": z_com,
                "kind": "zone",
                "phase": "http_request_dynamic_redirect",
                "name": "developing-today.com forwarding (Porkbun parity, pki carved out)",
            },
        ],
        "zone_settings": [
            {"id": "always_use_https", "zone_id": z_today, "value": "off"},
            {"id": "automatic_https_rewrites", "zone_id": z_today, "value": "on"},
            {"id": "ssl", "zone_id": z_today, "value": "full"},
            {"id": "always_use_https", "zone_id": z_com, "value": "on"},
            {"id": "automatic_https_rewrites", "zone_id": z_com, "value": "on"},
            {"id": "ssl", "zone_id": z_com, "value": "full"},
            {"id": "min_tls_version", "zone_id": z_today, "value": "1.2"},
            {"id": "tls_1_3", "zone_id": z_today, "value": "on"},
            {"id": "security_level", "zone_id": z_today, "value": "medium"},
            {"id": "browser_check", "zone_id": z_today, "value": "on"},
            {"id": "opportunistic_encryption", "zone_id": z_today, "value": "on"},
            {"id": "http3", "zone_id": z_today, "value": "on"},
            {"id": "always_online", "zone_id": z_today, "value": "on"},
            {"id": "email_obfuscation", "zone_id": z_today, "value": "on"},
            {"id": "min_tls_version", "zone_id": z_com, "value": "1.2"},
            {"id": "tls_1_3", "zone_id": z_com, "value": "on"},
            {"id": "security_level", "zone_id": z_com, "value": "medium"},
            {"id": "browser_check", "zone_id": z_com, "value": "on"},
            {"id": "opportunistic_encryption", "zone_id": z_com, "value": "on"},
            {"id": "http3", "zone_id": z_com, "value": "on"},
            {"id": "always_online", "zone_id": z_com, "value": "on"},
            {"id": "email_obfuscation", "zone_id": z_com, "value": "on"},
            {"id": "security_header", "zone_id": z_today, "value": {}},
            {"id": "security_header", "zone_id": z_com, "value": {}},
        ],
        "zone_dnssec": [
            {"zone_id": z_today, "status": "active"},
            {"zone_id": z_com, "status": "active"},
        ],
        "r2_buckets": [
            {"account_id": acct, "name": "pki-artifacts", "jurisdiction": "default"},
        ],
        "r2_custom_domains": [
            {
                "account_id": acct,
                "bucket_name": "pki-artifacts",
                "domain": "pki.developing.today",
                "zone_id": z_today,
                "enabled": True,
            }
        ],
        "workers_custom_domains": [
            {
                "id": f"wd-{name}",
                "account_id": acct,
                "zone_id": z_today,
                "hostname": f"{name}.developing.today",
                "service": name,
                "enabled": True,
            }
            for name in [
                "agent-inbox",
                "atlas-search",
                "bedside-and-away-backend",
                "cold-store-rehydrator",
                "d1-gateway",
                "decision-events",
                "developing-today-backup",
                "drive-door",
                "fleet-conductor-hosted",
                "fleet-hosted",
                "github-ci",
                "id-explorer",
                "id-hosted-worker",
                "id-launchpad",
                "lab-ops-hub",
                "muse-agent-handoff",
                "nix-cache",
                "pkarr",
                "pm-dispatch-hosted",
                "pm-notify",
                "pm-service",
                "voice-line",
                "webhook-gateway",
            ]
        ]
        + [
            {
                "id": "wd-mcp-today",
                "account_id": acct,
                "zone_id": z_today,
                "hostname": "mcp.developing.today",
                "service": "mcpx",
                "enabled": True,
            },
            {
                "id": "wd-mcp-com",
                "account_id": acct,
                "zone_id": z_com,
                "hostname": "mcp.developing-today.com",
                "service": "mcpx",
                "enabled": True,
            },
        ],
        "workers_routes": [
            {
                "id": "11a37b981ad948a0bbb9c190ad49b5e1",
                "zone_id": z_today,
                "pattern": "pki.developing.today/ocsp",
                "script": "pki-ocsp",
            },
            {
                "id": "74985fa03a03434b9113f377e8d03538",
                "zone_id": z_today,
                "pattern": "pki.developing.today/ocsp/*",
                "script": "pki-ocsp",
            },
        ],
    }


def _assert_no_destroy_statements(testcase: unittest.TestCase, hcl: str) -> None:
    """Oracle: generated imports.tf never declares destroy, removed, or lifecycle destroy."""
    for line in hcl.splitlines():
        stripped = line.strip()
        if stripped.startswith("#"):
            continue
        for forbidden in (
            "removed {",
            "destroy =",
            "prevent_destroy = false",
            "force_destroy",
            "replace_triggered_by",
        ):
            testcase.assertNotIn(
                forbidden, stripped, f"forbidden construct found: {stripped!r}"
            )


class TestImportInventory(unittest.TestCase):
    def test_strict_cli_rejects_bad_args(self) -> None:
        """Oracle: operator script argument contract (#3352)."""
        cases = [
            [],
            ["--unknown-flag"],
            ["--empty"],  # abbreviated --empty-live
            ["--empty-live", "stray-positional"],
            ["--live-json"],  # missing value
            ["--live-json", "/tmp/a.json", "--empty-live"],  # mutually exclusive
            ["--empty-live", "--tf-dir="],  # empty value
            ["--empty-live", "--imports-out", "   "],  # whitespace-only value
            ["--empty-live", "--account-id="],
        ]
        for argv in cases:
            with self.subTest(argv=argv):
                proc = subprocess.run(
                    [sys.executable, "-I", str(SCRIPT), *argv],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(
                    proc.returncode, 2, f"argv={argv} stderr={proc.stderr!r}"
                )

    def test_real_cloudflare_tf_empty_live(self) -> None:
        """Oracle: real infra/cloudflare/*.tf parses cleanly; --empty-live emits zero imports."""
        with tempfile.TemporaryDirectory() as td:
            imports_out = Path(td) / "imports.tf"
            report_out = Path(td) / "report.json"
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--empty-live",
                    "--imports-out",
                    str(imports_out),
                    "--report-out",
                    str(report_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            report = json.loads(report_out.read_text(encoding="utf-8"))
            self.assertEqual(report["counts"]["declared-missing-live"], 110)
            self.assertEqual(report["counts"]["matched-import"], 0)
            self.assertEqual(report["counts"]["live-unmanaged"], 0)
            self.assertEqual(report["counts"]["ambiguous"], 0)
            self.assertEqual(report["counts"]["emitted_import_blocks"], 0)
            # Dual-account delegated subzones (#37268) are gated
            # dynamic: declared, zero instances until the gate opens.
            self.assertEqual(report["counts"]["gated_dynamic_resources"], 1)
            self.assertEqual(
                report["gated_resources"],
                ["cloudflare_zone.personal_delegated_subzone"],
            )
            hcl = imports_out.read_text(encoding="utf-8")
            self.assertNotIn("\nimport {", hcl)
            _assert_no_destroy_statements(self, hcl)

    def test_real_cloudflare_tf_full_live_roundtrip(self) -> None:
        """Oracle: full live snapshot matches all 110 instances without duplicating zones.tf imports."""
        snapshot = _make_full_live_snapshot()
        with tempfile.TemporaryDirectory() as td:
            live_path = Path(td) / "live.json"
            imports_out = Path(td) / "imports.tf"
            report_out = Path(td) / "report.json"
            live_path.write_text(json.dumps(snapshot), encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--live-json",
                    str(live_path),
                    "--imports-out",
                    str(imports_out),
                    "--report-out",
                    str(report_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            report = json.loads(report_out.read_text(encoding="utf-8"))
            self.assertEqual(report["counts"]["matched-import"], 110)
            self.assertEqual(report["counts"]["existing_import_blocks"], 10)
            self.assertEqual(report["counts"]["emitted_import_blocks"], 100)
            self.assertEqual(report["counts"]["declared-missing-live"], 0)
            self.assertEqual(report["counts"]["live-unmanaged"], 0)
            self.assertEqual(report["counts"]["ambiguous"], 0)

            hcl = imports_out.read_text(encoding="utf-8")
            _assert_no_destroy_statements(self, hcl)
            # Existing zones.tf import blocks must NOT be duplicated.
            self.assertNotIn("to = cloudflare_zone.developing_today\n", hcl)
            self.assertNotIn("to = cloudflare_zone.developing_today_com\n", hcl)
            # Expanded for_each placeholder must appear with exact bracketed address.
            self.assertIn(
                'to = cloudflare_dns_record.com_redirect_placeholders["*.code"]', hcl
            )
            self.assertIn(
                'to = cloudflare_dns_record.com_redirect_placeholders["@"]', hcl
            )
            # Dependent PKI resources resolve zone_id and bucket_name properly.
            self.assertIn(
                'id = "234b866b99ce2b142d7963d8d139cbfa/pki-artifacts/pki.developing.today"',
                hcl,
            )
            # Workers custom domains import as <account_id>/<domain_id>.
            self.assertIn('id = "234b866b99ce2b142d7963d8d139cbfa/wd-nix-cache"', hcl)
            self.assertIn(
                'id = "zones/8c2b73848a55fdda0291aabb9fd5d4f5/rs-today-1"', hcl
            )

    def test_ambiguous_matches_exit_3_and_never_guess(self) -> None:
        """Oracle: every ambiguity condition exits 3 and emits zero import for that resource."""
        base = _make_full_live_snapshot()
        config = inv.load_tf_dir(HERE)

        # Case 1: duplicate identical DNS record
        s1 = copy.deepcopy(base)
        s1["dns_records"].append(
            {
                "id": "c-news-dup",
                "zone_id": "6b678e8383852b0c872e87539eea2f2c",
                "name": "news.developing-today.com",
                "type": "CNAME",
                "content": "dt.smol.pub",
            }
        )
        r1 = inv.reconcile(config, s1)
        self.assertEqual(r1["counts"]["ambiguous"], 1)
        news_entry = next(
            x
            for x in r1["resources"]
            if x["address"] == "cloudflare_dns_record.com_news"
        )
        self.assertEqual(news_entry["status"], "ambiguous")
        self.assertFalse(news_entry["emit_import"])

        # Case 2: CNAME exists with different content (must not guess)
        s2 = copy.deepcopy(base)
        for rec in s2["dns_records"]:
            if rec["id"] == "c-news":
                rec["content"] = "other-target.example.com"
        r2 = inv.reconcile(config, s2)
        self.assertEqual(r2["counts"]["ambiguous"], 1)

        # Case 3: existing import block ID conflicts with live zone ID
        s3 = copy.deepcopy(base)
        s3["zones"][0]["id"] = "00000000000000000000000000000000"
        with tempfile.TemporaryDirectory() as td:
            lp = Path(td) / "live.json"
            lp.write_text(json.dumps(s3), encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--live-json",
                    str(lp),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 3, proc.stderr)
            report = json.loads(proc.stdout)
            self.assertGreaterEqual(report["counts"]["ambiguous"], 1)

        # Case 4: duplicate rulesets in same phase with non-matching names
        s4 = copy.deepcopy(base)
        s4["rulesets"].append(
            {
                "id": "rs-today-2",
                "zone_id": "8c2b73848a55fdda0291aabb9fd5d4f5",
                "kind": "zone",
                "phase": "http_request_dynamic_redirect",
                "name": "other ruleset A",
            }
        )
        s4["rulesets"][0]["name"] = "other ruleset B"
        r4 = inv.reconcile(config, s4)
        self.assertEqual(r4["counts"]["ambiguous"], 1)

    def test_live_unmanaged_and_strict_exit_codes(self) -> None:
        """Oracle: unmanaged resources are reported; exit 3 precedes exit 4 and 5."""
        snapshot = _make_full_live_snapshot()
        snapshot["dns_records"].append(
            {
                "id": "extra-txt-1",
                "zone_id": "8c2b73848a55fdda0291aabb9fd5d4f5",
                "name": "developing.today",
                "type": "TXT",
                "content": "google-site-verification=abc",
            }
        )
        snapshot["r2_buckets"].append(
            {
                "account_id": "234b866b99ce2b142d7963d8d139cbfa",
                "name": "unmanaged-bucket",
            }
        )
        with tempfile.TemporaryDirectory() as td:
            lp = Path(td) / "live.json"
            lp.write_text(json.dumps(snapshot), encoding="utf-8")

            p0 = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--live-json",
                    str(lp),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(p0.returncode, 0)
            rep = json.loads(p0.stdout)
            self.assertEqual(rep["counts"]["live-unmanaged"], 2)

            p4 = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--live-json",
                    str(lp),
                    "--fail-on-unmanaged",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(p4.returncode, 4)

            p5 = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT),
                    "--tf-dir",
                    str(HERE),
                    "--empty-live",
                    "--fail-on-missing",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(p5.returncode, 5)

    def test_api_result_envelope_and_certs(self) -> None:
        """Oracle: supports {result: [...]} API wrappers and cert pack / origin CA matching."""
        with tempfile.TemporaryDirectory() as td:
            tfd = Path(td)
            (tfd / "certs.tf").write_text(
                """
resource "cloudflare_zone" "z" {
  account = { id = "acct1" }
  name    = "example.test"
  type    = "full"
}
resource "cloudflare_certificate_pack" "p" {
  zone_id = cloudflare_zone.z.id
  hosts   = ["b.example.test", "a.example.test"]
}
resource "cloudflare_origin_ca_certificate" "oc" {
  hostnames = ["example.test", "*.example.test"]
}
""",
                encoding="utf-8",
            )
            snapshot = {
                "account_id": "acct1",
                "zones": {"result": [{"id": "z1", "name": "example.test"}]},
                "certificate_packs": {
                    "result": [
                        {
                            "id": "cp1",
                            "zone_id": "z1",
                            "hosts": ["a.example.test", "b.example.test"],
                        }
                    ]
                },
                "origin_ca_certificates": {
                    "result": [
                        {"id": "oc1", "hostnames": ["*.example.test", "example.test"]}
                    ]
                },
            }
            config = inv.load_tf_dir(tfd)
            rep = inv.reconcile(config, snapshot)
            self.assertEqual(rep["counts"]["matched-import"], 3)
            self.assertEqual(rep["counts"]["ambiguous"], 0)
            hcl = inv.render_imports_tf(rep)
            self.assertIn('id = "z1/cp1"', hcl)
            self.assertIn('id = "oc1"', hcl)
            _assert_no_destroy_statements(self, hcl)

    def test_property_permutation_invariance_and_no_destroy(self) -> None:
        """PBT oracle: shuffling snapshot lists preserves byte-identical output and zero destroys."""
        config = inv.load_tf_dir(HERE)
        base = _make_full_live_snapshot()
        # Add unmanaged records so unmanaged sorting is also exercised.
        for i in range(5):
            base["dns_records"].append(
                {
                    "id": f"extra-{i}",
                    "zone_id": "8c2b73848a55fdda0291aabb9fd5d4f5",
                    "name": f"u{i}.developing.today",
                    "type": "A",
                    "content": f"192.0.2.{i + 1}",
                }
            )
        baseline_report = inv.reconcile(config, base)
        baseline_json = json.dumps(baseline_report, indent=2, sort_keys=True)
        baseline_hcl = inv.render_imports_tf(baseline_report)
        _assert_no_destroy_statements(self, baseline_hcl)

        rng = random.Random(20261219)
        list_keys = [
            "zones",
            "dns_records",
            "rulesets",
            "zone_settings",
            "r2_buckets",
            "r2_custom_domains",
            "workers_custom_domains",
            "workers_routes",
        ]
        for trial in range(25):
            permuted = copy.deepcopy(base)
            for key in list_keys:
                rng.shuffle(permuted[key])
            # Randomly drop a subset of records to also exercise partial live states.
            if trial % 2 == 1:
                kept = permuted["dns_records"][
                    : rng.randint(0, len(permuted["dns_records"]))
                ]
                permuted["dns_records"] = kept
                r_a = inv.reconcile(config, permuted)
                hcl_a = inv.render_imports_tf(r_a)
                _assert_no_destroy_statements(self, hcl_a)
                for key in list_keys:
                    rng.shuffle(permuted[key])
                r_b = inv.reconcile(config, permuted)
                self.assertEqual(
                    json.dumps(r_a, indent=2, sort_keys=True),
                    json.dumps(r_b, indent=2, sort_keys=True),
                )
                self.assertEqual(hcl_a, inv.render_imports_tf(r_b))
            else:
                rep = inv.reconcile(config, permuted)
                self.assertEqual(
                    json.dumps(rep, indent=2, sort_keys=True), baseline_json
                )
                self.assertEqual(inv.render_imports_tf(rep), baseline_hcl)

    def test_in_process_main_smoke(self) -> None:
        """Oracle: main() returns 0 and emits valid JSON on stdout with --empty-live."""
        buf_out, buf_err = io.StringIO(), io.StringIO()
        with redirect_stdout(buf_out), redirect_stderr(buf_err):
            rc = inv.main(["--tf-dir", str(HERE), "--empty-live"])
        self.assertEqual(rc, 0, buf_err.getvalue())
        parsed = json.loads(buf_out.getvalue())
        self.assertEqual(parsed["schema_version"], 1)


if __name__ == "__main__":
    unittest.main()
