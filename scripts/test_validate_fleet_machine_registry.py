#!/usr/bin/env python3
"""Tests for validate-fleet-machine-registry.py (#2179 §3 shape).

Oracle: the registry shape defined in
doc/2026-11-04T05-15-02Z_design_machine-onboarding-standard-v1 (§3).
Run: python3 -m unittest scripts.test_validate_fleet_machine_registry
(or execute this file directly). Requires PyYAML.
"""

import copy
import importlib.util
import pathlib
import unittest

import yaml

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "validate_fleet_machine_registry", HERE / "validate-fleet-machine-registry.py"
)
validator = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(validator)

REGISTRY = HERE.parent / "doc" / "fleet-machine-registry.yaml"


def valid_record():
    return {
        "id": "amd-6",
        "hostname": "amd",
        "state": "active",
        "roles": ["execution"],
        "links": {"talos_inventory": None, "evidence_issues": []},
        "access": {"ssh": "user@amd-6", "opencode_server": "http://127.0.0.1:13420"},
        "capabilities": {
            "queue_worker": True,
            "opencode_sessions": True,
            "builds": True,
            "gpu": False,
        },
        "capacity": {
            "max_sessions": 12,
            "cpu_cores": 16,
            "ram_gb": 123,
            "worktree_disk_gb": 3372,
        },
        "secrets": ["github-gh-auth"],
        "health": {"source": "watchdog", "last_seen": None, "status": "unknown"},
    }


def doc_with(rec):
    return {"machines": [rec]}


class RegistryShapeTests(unittest.TestCase):
    def test_shipped_registry_is_valid(self):
        # Oracle: the §3 shape against the real artifact this PR lands.
        with open(REGISTRY, encoding="utf-8") as fh:
            self.assertEqual(validator.validate(yaml.safe_load(fh)), [])

    def test_minimal_valid_record_passes(self):
        self.assertEqual(validator.validate(doc_with(valid_record())), [])

    def test_missing_field_fails(self):
        rec = valid_record()
        del rec["capacity"]
        errors = validator.validate(doc_with(rec))
        self.assertTrue(any("capacity" in e for e in errors), errors)

    def test_unknown_state_fails(self):
        rec = valid_record()
        rec["state"] = "online"
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_duplicate_id_fails(self):
        doc = {"machines": [valid_record(), copy.deepcopy(valid_record())]}
        errors = validator.validate(doc)
        self.assertTrue(any("duplicate" in e for e in errors), errors)

    def test_both_combined_with_other_roles_fails(self):
        rec = valid_record()
        rec["roles"] = ["both", "execution"]
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_active_with_zero_capacity_fails(self):
        rec = valid_record()
        rec["capacity"]["cpu_cores"] = 0
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_declared_with_zero_capacity_passes(self):
        # A machine that has not joined yet declares its record before its
        # capacity is measured; positivity binds only `active` records.
        rec = valid_record()
        rec["state"] = "declared"
        rec["capacity"] = {
            "max_sessions": 0,
            "cpu_cores": 0,
            "ram_gb": 0,
            "worktree_disk_gb": 0,
        }
        self.assertEqual(validator.validate(doc_with(rec)), [])

    def test_secret_value_shaped_entry_fails(self):
        rec = valid_record()
        rec["secrets"] = ["ghp_0123456789abcdef0123456789abcdef"]
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_server_url_must_be_a_plain_http_endpoint(self):
        # Oracle: code#20506. The watchdog sends opencode_server across a
        # remote shell, so the declaration is held to scheme, host and port.
        for good in (
            "http://127.0.0.1:13420",
            "https://amd-6.example:443/opencode",
            "http://[::1]:13420",
        ):
            rec = valid_record()
            rec["access"]["opencode_server"] = good
            self.assertEqual(validator.validate(doc_with(rec)), [], good)
        for bad in (
            "http://127.0.0.1:13420;touch /tmp/pwned",
            "http://127.0.0.1:13420$(id)",
            "http://127.0.0.1:13420 `id`",
            "http://127.0.0.1",
            "ftp://127.0.0.1:21",
            "127.0.0.1:13420",
            "http://user@127.0.0.1:13420",
            "http://127.0.0.1:13420/?x=1",
            "http://127.0.0.1:notaport",
            "http://127.0.0.1:13420'",
        ):
            rec = valid_record()
            rec["access"]["opencode_server"] = bad
            errors = validator.validate(doc_with(rec))
            self.assertTrue(
                any("opencode_server must be an http(s) URL" in e for e in errors),
                f"{bad!r} passed: {errors}",
            )

    def test_unknown_health_status_fails(self):
        rec = valid_record()
        rec["health"]["status"] = "fine"
        self.assertTrue(validator.validate(doc_with(rec)))


def earned_health(status="healthy"):
    """A health block as the watchdog writes it: status + checks record."""
    return {
        "source": "watchdog",
        "last_seen": "2026-11-22T19:00:00Z",
        "status": status,
        "checks": {
            "reported_at": "2026-11-22T19:00:00Z",
            "reachable": {"state": "ok", "ssh": True, "opencode_server_http": 200},
            "load_headroom": {"state": "ok", "load15": 6.0, "cpu_cores": 16},
            "disk_headroom": {"state": "ok", "free_pct": 42.0},
            "sessions": {"state": "ok", "listed": 50, "active_within_cadence": 3},
            "last_queue_job": {"state": "ok", "task_id": 21084},
        },
    }


class HealthEarningTests(unittest.TestCase):
    """Oracle: §1.5 — health is a watchdog-written cache; a hand-written
    pass is fabricated and must fail validation."""

    def test_watchdog_written_health_passes(self):
        rec = valid_record()
        rec["health"] = earned_health()
        self.assertEqual(validator.validate(doc_with(rec)), [])

    def test_bare_handwritten_healthy_fails(self):
        rec = valid_record()
        rec["health"] = {"source": "watchdog", "last_seen": None, "status": "healthy"}
        errors = validator.validate(doc_with(rec))
        self.assertTrue(any("fabricated pass" in e for e in errors), errors)

    def test_status_with_last_seen_but_no_checks_fails(self):
        rec = valid_record()
        rec["health"] = {
            "source": "watchdog",
            "last_seen": "2026-11-22T19:00:00Z",
            "status": "healthy",
        }
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_last_seen_without_checks_fails_even_when_unknown(self):
        rec = valid_record()
        rec["health"] = {
            "source": "watchdog",
            "last_seen": "2026-11-22T19:00:00Z",
            "status": "unknown",
        }
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_partial_checks_record_fails(self):
        rec = valid_record()
        health = earned_health()
        del health["checks"]["sessions"]
        rec["health"] = health
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_unparseable_last_seen_fails(self):
        rec = valid_record()
        health = earned_health()
        health["last_seen"] = "yesterday-ish"
        rec["health"] = health
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_check_with_bad_state_fails(self):
        rec = valid_record()
        health = earned_health()
        health["checks"]["reachable"] = {"state": "probably"}
        rec["health"] = health
        self.assertTrue(validator.validate(doc_with(rec)))

    def test_unreachable_with_checks_record_passes(self):
        # An earned negative is valid health data, not a shape error.
        rec = valid_record()
        health = earned_health(status="unreachable")
        health["last_seen"] = "2026-11-22T18:00:00Z"  # last sighting stands
        health["checks"]["reachable"] = {
            "state": "failed",
            "ssh": True,
            "opencode_server_http": None,
        }
        rec["health"] = health
        self.assertEqual(validator.validate(doc_with(rec)), [])


# Display forms of a public NodeId (iroh prints 64 lowercase hex; pkarr
# names use 52-character z-base-32). Made-up values, not real hosts.
NODE_ID_HEX = "ae58ff8833241ac82d6ff7611046ed67" * 2
NODE_ID_Z32 = "ybndrfg8ejkmcpqxot1uwisza345h769" + "ybndrfg8ejkmcpqxot1u"


def with_offers():
    rec = valid_record()
    rec["transports"] = [
        {
            "name": "commander-door",
            "kind": "commander-door",
            "endpoint": {"url": "https://commander.example/mcp"},
            "credentials": ["desktop-commander.machine-bearer"],
        },
        {
            "name": "ssh",
            "kind": "ssh",
            "endpoint": {"target": "user@amd-6", "port": 22},
            "credentials": ["ssh.operator-key"],
        },
    ]
    rec["enrollment"] = {
        "opencode-lanes": ["commander-door", "ssh"],
        "external-mcp-clients": ["commander-door"],
    }
    return rec


class TransportOfferTests(unittest.TestCase):
    """#14714 — transport offers + enrollment (pooling design §1.2)."""

    def errors(self, rec):
        return validator.validate(doc_with(rec))

    def test_record_with_offers_passes(self):
        self.assertEqual(self.errors(with_offers()), [])

    def test_offers_are_optional(self):
        # Records that predate #14714 stay valid: no consumer change.
        self.assertNotIn("transports", valid_record())
        self.assertEqual(self.errors(valid_record()), [])

    def test_shipped_amd_record_carries_its_current_legs(self):
        with open(REGISTRY, encoding="utf-8") as fh:
            doc = yaml.safe_load(fh)
        amd = next(m for m in doc["machines"] if m["id"] == "amd-6")
        kinds = {o["kind"] for o in amd["transports"]}
        self.assertEqual(kinds, {"commander-door", "laptop-agent", "tsnet", "ssh"})
        names = {o["name"] for o in amd["transports"]}
        for offers in amd["enrollment"].values():
            self.assertTrue(set(offers) <= names)

    def test_round_trip_through_yaml_is_lossless_and_valid(self):
        rec = with_offers()
        text = yaml.safe_dump(doc_with(rec), sort_keys=False)
        back = yaml.safe_load(text)
        self.assertEqual(back, doc_with(rec))
        self.assertEqual(validator.validate(back), [])
        with open(REGISTRY, encoding="utf-8") as fh:
            shipped = yaml.safe_load(fh)
        again = yaml.safe_load(yaml.safe_dump(shipped, sort_keys=False))
        self.assertEqual(again, shipped)
        self.assertEqual(validator.validate(again), [])

    def test_unknown_kind_fails(self):
        rec = with_offers()
        rec["transports"][0]["kind"] = "carrier-pigeon"
        errors = self.errors(rec)
        self.assertTrue(any("kind 'carrier-pigeon'" in e for e in errors), errors)

    def test_credential_value_instead_of_name_fails(self):
        for value in (
            "ghp_16C7e42F292c6912E7710c838347Ae178B4a",
            "Bearer abc",
            "client_secret=s3cr3t",
            "a3f9c2e1b4d7a3f9c2e1b4d7a3f9c2e1",
            "token.9f8e7d6c5b4a39f8e7d6c5b4",
        ):
            rec = with_offers()
            rec["transports"][0]["credentials"] = [value]
            errors = self.errors(rec)
            self.assertTrue(
                any("credential name" in e for e in errors), (value, errors)
            )

    def test_credential_mapping_fails(self):
        rec = with_offers()
        rec["transports"][0]["credentials"] = [
            {"client_id": "id.access", "client_secret": "s"}
        ]
        self.assertTrue(any("credential name" in e for e in self.errors(rec)))

    def test_secret_key_beside_the_offer_fails(self):
        rec = with_offers()
        rec["transports"][0]["token"] = "abc"
        errors = self.errors(rec)
        self.assertTrue(any("unexpected keys ['token']" in e for e in errors), errors)

    def test_secret_in_endpoint_fails(self):
        rec = with_offers()
        rec["transports"][0]["endpoint"]["bearer"] = "abc"
        self.assertTrue(self.errors(rec))
        rec = with_offers()
        rec["transports"][0]["endpoint"]["url"] = "https://u:p@commander.example/mcp"
        self.assertTrue(self.errors(rec))
        rec = with_offers()
        rec["transports"][0]["endpoint"]["url"] = "https://commander.example/mcp?key=x"
        self.assertTrue(self.errors(rec))

    def test_offer_without_credential_fails_except_iroh(self):
        rec = with_offers()
        rec["transports"][1]["credentials"] = []
        self.assertTrue(self.errors(rec))
        rec = with_offers()
        rec["transports"].append(
            {
                "name": "iroh",
                "kind": "iroh",
                "endpoint": {"node_id": NODE_ID_HEX},
                "credentials": [],
            }
        )
        self.assertEqual(self.errors(rec), [])

    def test_kind_specific_endpoint_is_required(self):
        rec = with_offers()
        rec["transports"][1]["endpoint"] = {"port": 22}
        errors = self.errors(rec)
        self.assertTrue(any("must name ['target']" in e for e in errors), errors)

    def test_duplicate_offer_name_fails(self):
        rec = with_offers()
        rec["transports"][1]["name"] = "commander-door"
        self.assertTrue(any("duplicate offer" in e for e in self.errors(rec)))

    def test_enrollment_must_reference_offers_of_the_record(self):
        rec = with_offers()
        rec["enrollment"]["opencode-lanes"].append("tsnet")
        errors = self.errors(rec)
        self.assertTrue(any("'tsnet' is not an offer" in e for e in errors), errors)

    def test_enrollment_without_transports_fails(self):
        rec = with_offers()
        del rec["transports"]
        self.assertTrue(any("enrollment without" in e for e in self.errors(rec)))


def iroh_offer(node_id=NODE_ID_HEX, **endpoint):
    return {
        "name": "iroh",
        "kind": "iroh",
        "endpoint": {"node_id": node_id, **endpoint},
        "credentials": [],
    }


class IrohNodeIdCustodyTests(unittest.TestCase):
    """#14719 slice 4 — the host iroh NodeId custody contract
    (pkgs/deploy/iroh-nodeid.md): public NodeId only, bound to one
    registry identity, retired with it."""

    def errors(self, doc):
        return validator.validate(doc)

    def with_iroh(self, **endpoint):
        rec = with_offers()
        rec["transports"].append(iroh_offer(**endpoint))
        return rec

    def test_public_node_id_offer_passes(self):
        self.assertEqual(self.errors(doc_with(self.with_iroh())), [])
        relay = self.with_iroh(relay="https://relay.example")
        self.assertEqual(self.errors(doc_with(relay)), [])
        z32 = with_offers()
        z32["transports"].append(iroh_offer(node_id=NODE_ID_Z32))
        self.assertEqual(self.errors(doc_with(z32)), [])

    def test_offer_can_be_enrolled(self):
        rec = self.with_iroh()
        rec["enrollment"]["opencode-lanes"].append("iroh")
        self.assertEqual(self.errors(doc_with(rec)), [])

    def test_node_id_that_is_not_a_public_key_shape_fails(self):
        for value in (
            "ae58ff8833241ac82d6ff7611046ed67",  # 16 bytes: too short
            NODE_ID_HEX.upper(),  # not the display form
            NODE_ID_HEX * 2,  # 64 bytes: an ed25519 keypair (secret + public)
            "-----BEGIN PRIVATE KEY-----",
            "iroh-key",
            12345,
        ):
            rec = with_offers()
            rec["transports"].append(iroh_offer(node_id=value))
            errors = self.errors(doc_with(rec))
            self.assertTrue(any("public NodeId" in e for e in errors), (value, errors))

    def test_iroh_endpoint_takes_only_node_id_and_relay(self):
        for key, value in (
            ("secret_key", NODE_ID_HEX),
            ("address", "100.99.113.103"),
            ("url", "https://relay.example"),
        ):
            rec = self.with_iroh(**{key: value})
            errors = self.errors(doc_with(rec))
            self.assertTrue(any("iroh endpoint keys" in e for e in errors), errors)

    def test_iroh_offer_names_no_credentials(self):
        rec = self.with_iroh()
        rec["transports"][-1]["credentials"] = ["iroh.node-key"]
        errors = self.errors(doc_with(rec))
        self.assertTrue(any("names no credentials" in e for e in errors), errors)

    def test_one_iroh_offer_per_host_identity(self):
        rec = self.with_iroh()
        second = iroh_offer(node_id=NODE_ID_Z32)
        second["name"] = "iroh-2"
        rec["transports"].append(second)
        errors = self.errors(doc_with(rec))
        self.assertTrue(any("one NodeId" in e for e in errors), errors)

    def test_node_id_is_bound_to_one_record(self):
        first = self.with_iroh()
        other = self.with_iroh()
        other["id"] = "amd-7"
        errors = self.errors({"machines": [first, other]})
        self.assertTrue(any("already bound" in e for e in errors), errors)
        other["transports"][-1] = iroh_offer(node_id=NODE_ID_Z32)
        self.assertEqual(self.errors({"machines": [first, other]}), [])

    def test_retired_record_carries_no_iroh_offer(self):
        rec = self.with_iroh()
        rec["state"] = "retired"
        errors = self.errors(doc_with(rec))
        self.assertTrue(any("retired record" in e for e in errors), errors)
        rec["transports"].pop()
        self.assertEqual(self.errors(doc_with(rec)), [])

    def test_retired_node_id_cannot_move_to_another_identity(self):
        # Decommission removes the offer; reattaching the same NodeId to a
        # new identity while the old record still holds it is refused.
        old = self.with_iroh()
        old["state"] = "retired"
        new = self.with_iroh()
        new["id"] = "amd-7"
        errors = self.errors({"machines": [old, new]})
        self.assertTrue(any("already bound" in e for e in errors), errors)

    def test_shipped_registry_has_no_iroh_offer_yet(self):
        # Production key creation and activation are out of this slice.
        with open(REGISTRY, encoding="utf-8") as fh:
            doc = yaml.safe_load(fh)
        for rec in doc["machines"]:
            kinds = {o["kind"] for o in rec.get("transports", [])}
            self.assertNotIn("iroh", kinds, rec["id"])


if __name__ == "__main__":
    unittest.main()
