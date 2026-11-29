#!/usr/bin/env python3
"""Coverage for the iroh-dns-server deploy registration (#14719, slice 3).

Oracle: issue #14719 (the pkarr/DNS service is a named later slice of
the fleet-transport pilot) and design #13752 §2.2/§2.5 (pkarr packets
published through a pkarr relay and served over DNS by
iroh-dns-server; self-hosted under our zones from day one). The
invariants under test:

- The bundled registration config parses as the server's TOML config
  shape and binds both planes (DNS, pkarr HTTP) to loopback only -
  registration must not open a public door; publication is #14717.
- The registry entry's ports are exactly the bundled config's ports,
  so `deploy list`/render can never drift from what the binary will
  actually bind.
- The registration is wired end to end: services.nix carries the
  entry, pkgs/deploy/default.nix builds the wrapper package from the
  nixpkgs binary, and lib/default.nix passes that binary in (the
  hyphenated attr cannot auto-fill) and pins the target in the
  deploy-list check.

Stdlib-only, deterministic. Reads the sibling files in place.

Usage: test_iroh_dns_server.py
"""

import os
import re
import tomllib
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))


def read(path):
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


class BundledConfigTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with open(os.path.join(HERE, "iroh-dns-server.toml"), "rb") as fh:
            cls.config = tomllib.load(fh)

    def test_both_planes_bind_loopback_only(self):
        self.assertEqual(self.config["dns"]["bind_addr"], "127.0.0.1")
        self.assertEqual(self.config["http"]["bind_addr"], "127.0.0.1")

    def test_no_https_or_metrics_plane(self):
        # An [https] section would make the server request certificates
        # for its domains; registration stays plain-loopback HTTP.
        self.assertNotIn("https", self.config)
        self.assertNotIn("metrics", self.config)

    def test_origin_names_are_placeholders_not_live_zones(self):
        # The real zone is #14717's publication decision; the bundled
        # config must not silently claim a production name.
        for origin in self.config["dns"]["origins"]:
            self.assertTrue(
                origin == "." or origin.endswith(".example."),
                f"origin {origin!r} is not a placeholder",
            )
        self.assertIn("irohdns.example", self.config["dns"]["default_soa"])


class RegistrationWiringTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.services = read(os.path.join(HERE, "services.nix"))
        cls.deploy_default = read(os.path.join(HERE, "default.nix"))
        cls.wrapper = read(os.path.join(HERE, "iroh-dns-server.nix"))
        with open(os.path.join(HERE, "iroh-dns-server.toml"), "rb") as fh:
            cls.config = tomllib.load(fh)
        cls.lib_default = read(
            os.path.join(REPO_ROOT, "lib", "default.nix")
        )

    def entry_block(self):
        match = re.search(
            r"\n  iroh-dns-server = \{(.*?)\n  \};", self.services, re.S
        )
        self.assertIsNotNone(match, "services.nix has no iroh-dns-server entry")
        return match.group(1)

    def test_registry_entry_shape(self):
        block = self.entry_block()
        self.assertIn("package = irohDnsServer;", block)
        self.assertIn('entryPoint = "bin/iroh-dns-server";', block)
        self.assertIn('user = "iroh-dns-server";', block)
        self.assertIn('targets = [ "laptop" ];', block)
        self.assertIn('class = "systemd";', block)
        self.assertIn("secrets = [ ];", block)

    def test_registry_ports_match_bundled_config(self):
        block = self.entry_block()
        ports_block = re.search(r"ports = \[(.*?)\];", block, re.S).group(1)
        registry_ports = sorted(
            int(p) for p in re.findall(r"\b(\d{2,5})\b", ports_block)
        )
        config_ports = sorted(
            [self.config["dns"]["port"], self.config["http"]["port"]]
        )
        self.assertEqual(registry_ports, config_ports)

    def test_wrapper_bundles_config_and_passes_it(self):
        self.assertIn("./iroh-dns-server.toml", self.wrapper)
        self.assertIn("--add-flags --config", self.wrapper)
        self.assertIn(
            "${irohDnsServerPkg}/bin/iroh-dns-server", self.wrapper
        )

    def test_deploy_default_builds_wrapper_from_nixpkgs_binary(self):
        self.assertIn("irohDnsServerPkg,", self.deploy_default)
        self.assertIn(
            "irohDnsServer = callPackage ./iroh-dns-server.nix "
            "{ inherit irohDnsServerPkg; };",
            self.deploy_default,
        )
        self.assertIn("irohDnsServer,", self.services)

    def test_lib_default_passes_binary_and_pins_list(self):
        self.assertIn("irohDnsServerPkg = pkgs.iroh-dns-server;", self.lib_default)
        self.assertIn('grep -q "iroh-dns-server" list.txt', self.lib_default)


if __name__ == "__main__":
    unittest.main()
