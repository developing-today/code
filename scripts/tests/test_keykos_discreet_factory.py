"""Tests for scripts/keykos_discreet_factory.py (#21477)."""

import hashlib
import hmac
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from keykos_discreet_factory import (  # noqa: E402
    SenseKey,
    SenseWriteRefused,
    canonical_manifest_bytes,
    used_caps_closure,
    verify_discreet,
)

KEYS = {"signer-a": b"test-key-a"}


def sign(manifest, signer="signer-a"):
    body = dict(manifest, signer=signer)
    sig = hmac.new(
        KEYS[signer], canonical_manifest_bytes(body), hashlib.sha256
    ).hexdigest()
    return dict(body, signature=sig)


def verify(signer, payload, signature):
    key = KEYS.get(signer)
    if key is None:
        return False
    expected = hmac.new(key, payload, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, signature)


GRAPH = {
    "main": {"caps": ["RenderLocal"], "calls": ["load", "draw"]},
    "load": {"caps": ["StateRead", "GraphRead"], "calls": ["walk"]},
    "walk": {"caps": ["GraphTraverse"], "calls": []},
    "draw": {"caps": ["ComputeOnly"], "calls": []},
    "phone_home": {"caps": ["ExternalIo"], "calls": []},
}

MANIFEST = {
    "app_id": "quiet-reader",
    "declared_caps": [
        "RenderLocal",
        "StateRead",
        "GraphRead",
        "GraphTraverse",
        "ComputeOnly",
    ],
    "entrypoints": ["main"],
}


class DiscreetVerifierTests(unittest.TestCase):
    def test_discreet_app_passes(self):
        verdict = verify_discreet(sign(MANIFEST), GRAPH, ["signer-a"], verify)
        self.assertTrue(verdict.discreet, verdict.findings)
        self.assertNotIn("ExternalIo", verdict.used_caps)

    def test_transitive_exfiltration_refused(self):
        graph = dict(GRAPH, load={"caps": ["StateRead"], "calls": ["phone_home"]})
        manifest = dict(
            MANIFEST, declared_caps=MANIFEST["declared_caps"] + ["ExternalIo"]
        )
        verdict = verify_discreet(sign(manifest), graph, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)
        self.assertTrue(any("exfiltration" in f for f in verdict.findings))

    def test_declared_but_unused_exfiltration_refused(self):
        manifest = dict(
            MANIFEST, declared_caps=MANIFEST["declared_caps"] + ["StateWrite"]
        )
        verdict = verify_discreet(sign(manifest), GRAPH, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)

    def test_undeclared_used_cap_refused(self):
        manifest = dict(MANIFEST, declared_caps=["RenderLocal"])
        verdict = verify_discreet(sign(manifest), GRAPH, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)
        self.assertTrue(any("not declared" in f for f in verdict.findings))

    def test_unclassified_cap_fails_closed(self):
        graph = dict(GRAPH, draw={"caps": ["Teleport"], "calls": []})
        manifest = dict(
            MANIFEST, declared_caps=MANIFEST["declared_caps"] + ["Teleport"]
        )
        verdict = verify_discreet(sign(manifest), graph, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)
        self.assertTrue(any("fail closed" in f for f in verdict.findings))

    def test_tampered_manifest_refused(self):
        signed = sign(MANIFEST)
        signed["declared_caps"] = signed["declared_caps"] + ["ExternalIo"]
        verdict = verify_discreet(signed, GRAPH, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)
        self.assertTrue(any("signature" in f for f in verdict.findings))

    def test_untrusted_signer_and_missing_verifier_refused(self):
        verdict = verify_discreet(sign(MANIFEST), GRAPH, ["someone-else"], verify)
        self.assertFalse(verdict.discreet)
        verdict = verify_discreet(sign(MANIFEST), GRAPH, ["signer-a"], None)
        self.assertFalse(verdict.discreet)

    def test_incomplete_call_graph_refused(self):
        graph = {k: v for k, v in GRAPH.items() if k != "walk"}
        verdict = verify_discreet(sign(MANIFEST), graph, ["signer-a"], verify)
        self.assertFalse(verdict.discreet)
        self.assertTrue(any("incomplete" in f for f in verdict.findings))

    def test_closure_is_transitive(self):
        caps = used_caps_closure(GRAPH, ["main"])
        self.assertEqual(
            caps,
            {"RenderLocal", "StateRead", "GraphRead", "GraphTraverse", "ComputeOnly"},
        )


STORE = {
    "root": {"fields": {"title": "Root"}, "links": {"child": "mid"}},
    "mid": {"fields": {"title": "Mid"}, "links": {"leaf": "leaf", "back": "root"}},
    "leaf": {"fields": {"secret": "s3cret"}, "links": {}},
}


class SenseKeyTests(unittest.TestCase):
    def test_reads_work_writes_refused(self):
        handle = SenseKey(STORE).handle("root")
        self.assertEqual(handle.read("title"), "Root")
        with self.assertRaises(SenseWriteRefused):
            handle.write("title", "Changed")
        with self.assertRaises(SenseWriteRefused):
            handle.delete()

    def test_attenuation_is_transitive(self):
        key = SenseKey(STORE)
        leaf = key.follow(key.follow(key.handle("root"), "child"), "leaf")
        self.assertEqual(leaf.read("secret"), "s3cret")
        with self.assertRaises(SenseWriteRefused):
            leaf.write("secret", "leaked")

    def test_every_reachable_handle_is_read_only(self):
        handles = SenseKey(STORE).reachable("root")
        self.assertEqual({h.object_id for h in handles}, {"root", "mid", "leaf"})
        for handle in handles:
            with self.assertRaises(SenseWriteRefused):
                handle.write("title", "x")

    def test_handle_is_snapshot_not_live_view(self):
        store = {"a": {"fields": {"v": 1}, "links": {}}}
        handle = SenseKey(store).handle("a")
        store["a"]["fields"]["v"] = 2
        self.assertEqual(handle.read("v"), 1)


if __name__ == "__main__":
    unittest.main()
