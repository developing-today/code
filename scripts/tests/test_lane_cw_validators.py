"""Lane CW validator tests: #25811 JOSE OKP, #24665 RFC 8707,
#24733 RFC 9266 tls-exporter."""

import base64
import hashlib
import importlib.util
import json
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


jose = load("jose_okp")
resource = load("rfc8707_resource")
exporter = load("rfc9266_tls_exporter")


def b64(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def jwk(crv, length, **extra):
    return {"kty": "OKP", "crv": crv, "x": b64(bytes(range(length))), **extra}


class JoseOkpTests(unittest.TestCase):
    def test_signing_curves_accepted_for_eddsa(self):
        for crv, length in (("Ed25519", 32), ("Ed448", 57)):
            out = jose.validate_okp_jwk(
                jwk(crv, length, alg="EdDSA", use="sig"), "eddsa"
            )
            self.assertEqual(out["crv"], crv)

    def test_agreement_curves_rejected_for_eddsa(self):
        for crv, length in (("X25519", 32), ("X448", 56)):
            with self.assertRaises(jose.OkpError):
                jose.validate_okp_jwk(jwk(crv, length), "eddsa")

    def test_signing_curves_rejected_for_ecdh_es(self):
        for crv, length in (("Ed25519", 32), ("Ed448", 57)):
            with self.assertRaises(jose.OkpError):
                jose.validate_okp_jwk(jwk(crv, length), "ecdh-es")

    def test_agreement_curves_accepted_for_ecdh_es(self):
        for crv, length in (("X25519", 32), ("X448", 56)):
            out = jose.validate_okp_jwk(jwk(crv, length, alg="ECDH-ES"), "ecdh-es")
            self.assertEqual(out["crv"], crv)

    def test_private_and_malformed_keys_rejected(self):
        with self.assertRaises(jose.OkpError):
            jose.validate_okp_jwk(jwk("Ed25519", 32, d=b64(b"\x01" * 32)), "eddsa")
        with self.assertRaises(jose.OkpError):
            jose.validate_okp_jwk(jwk("Ed25519", 31), "eddsa")
        with self.assertRaises(jose.OkpError):
            jose.validate_okp_jwk(
                {"kty": "EC", "crv": "Ed25519", "x": b64(b"\x00" * 32)}, "eddsa"
            )
        with self.assertRaises(jose.OkpError):
            jose.validate_okp_jwk(jwk("Ed25519", 32, alg="ECDH-ES"), "eddsa")

    def test_thumbprint_hashes_only_required_members(self):
        key = jwk("Ed25519", 32, kid="abc", use="sig", alg="EdDSA")
        required = {"crv": "Ed25519", "kty": "OKP", "x": key["x"]}
        expected = b64(
            hashlib.sha256(
                json.dumps(required, sort_keys=True, separators=(",", ":")).encode()
            ).digest()
        )
        self.assertEqual(jose.okp_thumbprint(key), expected)
        # Extra members never change the thumbprint.
        self.assertEqual(jose.okp_thumbprint(jwk("Ed25519", 32)), expected)


class ResourceTests(unittest.TestCase):
    REGISTERED = ["https://api.example.com/", "https://files.example.com/data"]

    def test_canonicalizes_case_default_port_and_root_slash(self):
        self.assertEqual(
            resource.canonical_resource("HTTPS://API.Example.COM:443/"),
            "https://api.example.com",
        )

    def test_rejects_fragment_userinfo_and_relative(self):
        for bad in (
            "https://api.example.com/#frag",
            "https://u@api.example.com",
            "/relative",
            "api.example.com",
            "https://api.example.com/a b",
        ):
            with self.assertRaises(resource.ResourceError):
                resource.canonical_resource(bad)

    def test_known_single_resource_resolves(self):
        self.assertEqual(
            resource.validate_token_request("https://api.example.com", self.REGISTERED),
            "https://api.example.com",
        )

    def test_unknown_and_multi_resource_are_invalid_target(self):
        for bad in (
            "https://other.example.com",
            ["https://api.example.com", "https://files.example.com/data"],
        ):
            with self.assertRaises(resource.ResourceError) as ctx:
                resource.validate_token_request(bad, self.REGISTERED)
            self.assertEqual(ctx.exception.error, "invalid_target")

    def test_absent_resource_only_when_unambiguous(self):
        self.assertEqual(
            resource.validate_token_request(None, ["https://api.example.com"]),
            "https://api.example.com",
        )
        with self.assertRaises(resource.ResourceError):
            resource.validate_token_request(None, self.REGISTERED)

    def test_audience_must_be_exactly_self(self):
        self.assertEqual(
            resource.validate_audience(
                "https://api.example.com/", "https://api.example.com"
            ),
            "https://api.example.com",
        )
        self.assertEqual(
            resource.validate_audience(
                ["https://api.example.com"], "https://api.example.com"
            ),
            "https://api.example.com",
        )
        for bad in (
            "https://files.example.com/data",
            ["https://api.example.com", "https://files.example.com/data"],
            [],
            None,
        ):
            with self.assertRaises(resource.ResourceError):
                resource.validate_audience(bad, "https://api.example.com")


class TlsExporterTests(unittest.TestCase):
    def test_tls13_exact_parameters(self):
        params = exporter.validate_tls_exporter(tls_version="1.3")
        self.assertEqual(
            params, {"label": "EXPORTER-Channel-Binding", "context": b"", "length": 32}
        )

    def test_wrong_label_context_or_length_rejected(self):
        for kwargs in (
            {"label": "EXPORTER-Channel-Binding "},
            {"label": "tls-exporter"},
            {"context": b"x"},
            {"length": 16},
            {"length": 64},
        ):
            with self.assertRaises(exporter.ChannelBindingError):
                exporter.validate_tls_exporter(tls_version="1.3", **kwargs)

    def test_legacy_without_ems_rejected(self):
        for version in ("1.0", "1.1", "1.2"):
            with self.assertRaises(exporter.ChannelBindingError):
                exporter.validate_tls_exporter(tls_version=version)

    def test_legacy_with_ems_accepted(self):
        params = exporter.validate_tls_exporter(
            tls_version="1.2", extended_master_secret=True
        )
        self.assertEqual(params["length"], 32)

    def test_binding_value_is_32_bytes(self):
        self.assertEqual(exporter.check_binding_value(b"\x00" * 32), b"\x00" * 32)
        for bad in (b"\x00" * 31, "x" * 32, None):
            with self.assertRaises(exporter.ChannelBindingError):
                exporter.check_binding_value(bad)


if __name__ == "__main__":
    unittest.main()
