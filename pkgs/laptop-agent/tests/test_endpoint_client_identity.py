#!/usr/bin/env python3
"""Tests for the daemon endpoint's Broker TLS Phase 2 (BT-6, #14404).

With LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE naming an active BT-2 trust
store, the endpoint requests an optional `broker-client` leaf, logs its
fingerprint beside the token's hash on every request, keeps the token
required, and never denies a cert/token pairing.

Run with: python3 -m unittest discover -s pkgs/laptop-agent/tests
Needs the openssl CLI; the tests skip without it.
"""

import hashlib
import json
import shutil
import ssl
import subprocess
import sys
import tempfile
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_endpoint_tls import (
    AGENT,
    OPENSSL,
    TOKEN,
    _openssl,
    agent_env,
    free_port,
    mint_pki,
)

CLASSICAL = "public/bundles/roots-classical.pem"


def mint_client_leaf(d, ca_dir, name, san):
    """A clientAuth leaf signed by the CA in `ca_dir`, with the given SAN."""
    _openssl(
        "req",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:P-256",
        "-nodes",
        "-keyout",
        f"{name}.key",
        "-out",
        f"{name}.csr",
        "-subj",
        "/CN=broker-client",
        cwd=d,
    )
    Path(d, f"{name}.ext").write_text(
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature\n"
        "extendedKeyUsage=clientAuth\n"
        f"subjectAltName={san}\n"
    )
    _openssl(
        "x509",
        "-req",
        "-in",
        f"{name}.csr",
        "-CA",
        str(Path(ca_dir, "ca.pem")),
        "-CAkey",
        str(Path(ca_dir, "ca.key")),
        "-CAcreateserial",
        "-out",
        f"{name}.pem",
        "-days",
        "2",
        "-extfile",
        f"{name}.ext",
        cwd=d,
    )
    return str(Path(d, f"{name}.pem")), str(Path(d, f"{name}.key"))


def write_trust_store(store, anchors_pem, *, activate=True, drift=False):
    """A minimal active BT-2 trust store holding `anchors_pem` as its
    classical anchors, laid out as fleet_cert::trust writes it."""
    bundle = Path(store, "versions", "1")
    (bundle / "public" / "bundles").mkdir(parents=True)
    data = Path(anchors_pem).read_bytes()
    (bundle / CLASSICAL).write_bytes(data)
    digest = hashlib.sha256(data).hexdigest()
    manifest = {
        "schema": "fleet-cert-manifest/v1",
        "files": [
            {
                "path": CLASSICAL,
                "kind": "trust-roots",
                "sha256": digest,
                "bytes": len(data),
                "visibility": "public",
            }
        ],
    }
    (bundle / "manifest.json").write_text(json.dumps(manifest))
    content = hashlib.sha256(f"{CLASSICAL}:{digest}\n".encode()).hexdigest()
    if drift:
        content = "0" * 64
    state = {
        "schema": "fleet-cert-trust-store/v1",
        "active": (
            {"version": 1, "bundle_id": "test-trust", "content_sha256": content}
            if activate
            else None
        ),
        "previous": None,
        "staged": None,
        "acks": [],
    }
    Path(store, "store.json").write_text(json.dumps(state))
    return store


def der_sha256(pem_path):
    der = ssl.PEM_cert_to_DER_cert(Path(pem_path).read_text())
    return hashlib.sha256(der).hexdigest()


@unittest.skipUnless(OPENSSL, "openssl CLI not on PATH")
class EndpointClientIdentityTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.mkdtemp()
        cls.pki = mint_pki(cls.dir)
        cls.token_path = str(Path(cls.dir, "token"))
        Path(cls.token_path).write_text(TOKEN + "\n")
        cls.client = mint_client_leaf(
            cls.dir,
            cls.dir,
            "client",
            "DNS:laptop-agent-test.internal,IP:100.64.0.7",
        )
        cls.off_profile = mint_client_leaf(
            cls.dir, cls.dir, "offprofile", "DNS:localhost,IP:127.0.0.1"
        )
        cls.store = write_trust_store(str(Path(cls.dir, "store")), cls.pki["ca"])

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.dir, ignore_errors=True)

    def _run(self, **extra):
        return subprocess.run(
            [sys.executable, str(AGENT)],
            env=agent_env(self.token_path, free_port(), **extra),
            capture_output=True,
            text=True,
            timeout=20,
            check=False,
        )

    def _start(self, store=None):
        port = free_port()
        extra = {
            "LAPTOP_AGENT_TLS_CERT_FILE": self.pki["cert"],
            "LAPTOP_AGENT_TLS_KEY_FILE": self.pki["key"],
        }
        if store is not None:
            extra["LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE"] = store
        proc = subprocess.Popen(
            [sys.executable, str(AGENT)],
            env=agent_env(self.token_path, port, **extra),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        self.addCleanup(self._stop, proc)
        deadline = time.time() + 15
        while time.time() < deadline:
            if proc.poll() is not None:
                self.fail(f"agent exited {proc.returncode}: {proc.stdout.read()}")
            try:
                self._get(port, "/health", self._ctx(), TOKEN)
                return proc, port
            except (urllib.error.URLError, ConnectionError, ssl.SSLError):
                time.sleep(0.1)
        self.fail("agent did not start")

    @staticmethod
    def _stop(proc):
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=10)

    def _output(self, proc):
        self._stop(proc)
        return proc.stdout.read()

    def _ctx(self, leaf=None):
        ctx = ssl.create_default_context(cafile=self.pki["ca"])
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        if leaf is not None:
            ctx.load_cert_chain(*leaf)
        return ctx

    @staticmethod
    def _get(port, path, ctx, token=None):
        headers = {"X-Agent-Token": token} if token is not None else {}
        req = urllib.request.Request(f"https://127.0.0.1:{port}{path}", headers=headers)
        with urllib.request.urlopen(req, timeout=5, context=ctx) as r:
            return r.status, json.loads(r.read())

    def test_a_client_leaf_is_logged_beside_the_token_and_the_token_stays_required(
        self,
    ):
        proc, port = self._start(self.store)
        status, _ = self._get(port, "/health", self._ctx(self.client), TOKEN)
        self.assertEqual(status, 200)
        with self.assertRaises(urllib.error.HTTPError) as cm:
            self._get(port, "/health", self._ctx(self.client), "wrong" * 8)
        self.assertEqual(cm.exception.code, 401)
        out = self._output(proc)
        self.assertIn("(TLS (dual-accept, Phase 2 optional client identity))", out)
        cert = der_sha256(self.client[0])
        token = hashlib.sha256(TOKEN.encode()).hexdigest()
        wrong = hashlib.sha256(("wrong" * 8).encode()).hexdigest()
        passed = f"cert_sha256={cert} token_sha256={token} precheck=passed"
        refused = f"cert_sha256={cert} token_sha256={wrong} precheck=unauthorized"
        self.assertIn(passed, out)
        self.assertIn(refused, out)
        self.assertNotIn(TOKEN, out)
        # Hash-only synthetic evidence for the BT-6 pairing record.
        print(
            f"BT6_SYNTHETIC_EVIDENCE broker=laptop-agent-daemon {passed}",
            file=sys.stderr,
        )
        print(
            f"BT6_SYNTHETIC_EVIDENCE broker=laptop-agent-daemon {refused}",
            file=sys.stderr,
        )

    def test_a_client_without_a_leaf_is_served_and_logged_as_none(self):
        proc, port = self._start(self.store)
        status, _ = self._get(port, "/health", self._ctx(), TOKEN)
        self.assertEqual(status, 200)
        with self.assertRaises(urllib.error.HTTPError) as cm:
            self._get(port, "/health", self._ctx())
        self.assertEqual(cm.exception.code, 401)
        out = self._output(proc)
        token = hashlib.sha256(TOKEN.encode()).hexdigest()
        self.assertIn(f"cert_sha256=none token_sha256={token} precheck=passed", out)
        self.assertIn(
            "cert_sha256=none token_sha256=missing precheck=unauthorized", out
        )

    def test_a_leaf_off_the_broker_client_profile_is_dropped(self):
        proc, port = self._start(self.store)
        with self.assertRaises((urllib.error.URLError, ConnectionError, ssl.SSLError)):
            self._get(port, "/health", self._ctx(self.off_profile), TOKEN)
        status, _ = self._get(port, "/health", self._ctx(self.client), TOKEN)
        self.assertEqual(status, 200)
        self.assertIn(
            "verified client certificate does not satisfy the broker-client profile",
            self._output(proc),
        )

    def test_a_leaf_from_another_ca_fails_the_handshake(self):
        proc, port = self._start(self.store)
        other = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, other, True)
        mint_pki(other)
        stranger = mint_client_leaf(
            other, other, "stranger", "DNS:stranger.internal,IP:100.64.0.8"
        )
        with self.assertRaises((urllib.error.URLError, ConnectionError, ssl.SSLError)):
            self._get(port, "/health", self._ctx(stranger), TOKEN)
        status, _ = self._get(port, "/health", self._ctx(), TOKEN)
        self.assertEqual(status, 200)
        self.assertIn("TLS handshake from 127.0.0.1 failed", self._output(proc))

    def test_phase1_logs_no_pairing(self):
        proc, port = self._start()
        status, _ = self._get(port, "/health", self._ctx(), TOKEN)
        self.assertEqual(status, 200)
        out = self._output(proc)
        self.assertIn("(TLS (dual-accept, Phase 1))", out)
        self.assertNotIn("BT-6 client identity pairing", out)

    def test_a_trust_store_without_the_endpoint_leaf_refuses_to_start(self):
        p = self._run(LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE=self.store)
        self.assertEqual(p.returncode, 3, p.stderr)
        self.assertIn("is set without LAPTOP_AGENT_TLS_CERT_FILE", p.stderr)

    def _refuses(self, store, needle):
        p = self._run(
            LAPTOP_AGENT_TLS_CERT_FILE=self.pki["cert"],
            LAPTOP_AGENT_TLS_KEY_FILE=self.pki["key"],
            LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE=store,
        )
        self.assertEqual(p.returncode, 3, p.stderr)
        self.assertIn("LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE=", p.stderr)
        self.assertIn(needle, p.stderr)

    def test_a_store_with_no_active_version_refuses_to_start(self):
        store = write_trust_store(tempfile.mkdtemp(), self.pki["ca"], activate=False)
        self.addCleanup(shutil.rmtree, store, True)
        self._refuses(store, "no active trust bundle")

    def test_a_drifted_store_refuses_to_start(self):
        store = write_trust_store(tempfile.mkdtemp(), self.pki["ca"], drift=True)
        self.addCleanup(shutil.rmtree, store, True)
        self._refuses(store, "bundle drift")

    def test_a_tampered_anchor_file_refuses_to_start(self):
        store = write_trust_store(tempfile.mkdtemp(), self.pki["ca"])
        self.addCleanup(shutil.rmtree, store, True)
        with open(Path(store, "versions", "1", CLASSICAL), "a") as f:
            f.write("\n")
        self._refuses(store, "does not match its manifest")

    def test_a_missing_store_refuses_to_start(self):
        self._refuses(str(Path(self.dir, "absent-store")), "not a BT-2 trust store")


if __name__ == "__main__":
    unittest.main()
