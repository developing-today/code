"""Scratch-only representation tests. Not a runtime authority test."""

import pathlib
import sqlite3
import unittest

SQL = pathlib.Path(__file__).with_name("proposed-schema.sql").read_text()
VALID = {
    "grant_id": "grant-1",
    "format_version": 1,
    "authority_kind": "pm-managed-v1",
    "owner_account": "owner-1",
    "owner_binding": "binding-1",
    "client_id": "client-1",
    "client_revision": 4,
    "principal_id": "principal-1",
    "tenant_id": "tenant-1",
    "host_id": "host-1",
    "protocol": "mcp",
    "operation": "declared.read",
    "schema_version": "v1",
    "session_id": "session-1",
    "issued_at": 100,
    "expires_at": 120,
    "consent_id": "consent-1",
}
IDENTIFIERS = (
    "grant_id",
    "owner_account",
    "owner_binding",
    "client_id",
    "principal_id",
    "tenant_id",
    "host_id",
    "operation",
    "schema_version",
    "session_id",
    "consent_id",
)


class FixtureTest(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript(SQL)

    def insert(self, row):
        cols = ",".join(row)
        placeholders = ",".join("?" for _ in row)
        self.db.execute(
            f"INSERT INTO proposed_relay_grant ({cols}) VALUES ({placeholders})",
            tuple(row.values()),
        )

    def test_empty_fixture_no_grants(self):
        self.assertEqual(
            self.db.execute("SELECT count(*) FROM proposed_relay_grant").fetchone(),
            (0,),
        )

    def test_complete_and_revoked_records(self):
        self.insert(VALID)
        self.insert(
            dict(
                VALID,
                grant_id="grant-2",
                consent_id="consent-2",
                revoked_at=111,
                revocation_id="revoke-2",
            )
        )
        self.assertEqual(
            self.db.execute("SELECT count(*) FROM proposed_relay_grant").fetchone(),
            (2,),
        )

    def test_missing_and_null_required_fields(self):
        for field in VALID:
            with self.subTest(field=field):
                with self.assertRaises(sqlite3.IntegrityError):
                    self.insert({k: v for k, v in VALID.items() if k != field})
                with self.assertRaises(sqlite3.IntegrityError):
                    self.insert(dict(VALID, **{field: None}))

    def test_noncanonical_identifiers(self):
        for field in IDENTIFIERS:
            for bad in (
                "",
                "*",
                "a*",
                "a b",
                " a",
                "a..b",
                "/a",
                "a,b",
                "a\n",
                "a\x00b",
                "a" * 129,
            ):
                with self.subTest(field=field, bad=bad):
                    with self.assertRaises(sqlite3.IntegrityError):
                        self.insert(dict(VALID, **{field: bad}))

    def test_invalid_version_authority_time_protocol_and_revision(self):
        for patch in (
            {"format_version": 2},
            {"authority_kind": "host-enrollment"},
            {"protocol": "*"},
            {"protocol": "raw"},
            {"client_revision": 0},
            {"client_revision": 1.5},
            {"client_revision": 9007199254740991},
            {"issued_at": -1},
            {"issued_at": 1.5},
            {"expires_at": 100},
            {"expires_at": 99},
            {"expires_at": 120.5},
            {"expires_at": 9007199254740992},
            {"revoked_at": 111},
            {"revocation_id": "revoke-1"},
            {"revoked_at": 99, "revocation_id": "revoke-1"},
            {"revoked_at": 110.5, "revocation_id": "revoke-1"},
            {"revoked_at": 111, "revocation_id": "*"},
        ):
            with self.subTest(patch=patch):
                with self.assertRaises(sqlite3.IntegrityError):
                    self.insert(dict(VALID, **patch))

    def test_ambiguous_grant_or_consent_identity(self):
        self.insert(VALID)
        with self.assertRaises(sqlite3.IntegrityError):
            self.insert(dict(VALID, consent_id="consent-2"))
        with self.assertRaises(sqlite3.IntegrityError):
            self.insert(dict(VALID, grant_id="grant-2"))


if __name__ == "__main__":
    unittest.main()
