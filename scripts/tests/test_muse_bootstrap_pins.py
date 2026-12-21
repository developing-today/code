#!/usr/bin/env python3
"""Bootstrap pin oracle: requested URLs and installed bytes equal the TSV fixtures.

All commands use a throwaway HOME and a fake curl; no network or live installs.
The mutation matrix checks the fail-closed table invariant before any artifact fetch.
"""

import bz2
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
BOOTSTRAP = ROOT / "scripts/muse/bootstrap.sh"
TABLE_URL = "https://raw.githubusercontent.com/developing-today/code/main/scripts/muse/pinned-binaries.tsv"
HEADER = "binary\tversion\turl\tsha256\tformat\tversion_args\n"
FLEET = b'#!/bin/sh\ncase "$1" in capabilities) echo \'{"domains":[{"name":"bridge","available":true}]}\';; version) echo "Source rev: fixture";; esac\n'
FAKE_CURL = """#!/usr/bin/env python3
import json, os, pathlib, shutil, sys
args = sys.argv[1:]
url = args[-1]
with open(os.environ["CURL_LOG"], "a") as log:
    log.write(url + "\\n")
sources = json.loads(pathlib.Path(os.environ["CURL_SOURCES"]).read_text())
if url not in sources:
    sys.exit(22)
shutil.copyfile(sources[url], args[args.index("-o") + 1])
"""


class BootstrapPinsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="bootstrap-pins-")
        self.addCleanup(self.tmp.cleanup)
        self.base = Path(self.tmp.name)
        self.home = self.base / "home"
        self.home.mkdir()
        self.script = self.base / "bootstrap.sh"
        shutil.copyfile(BOOTSTRAP, self.script)
        self.table = self.base / "pinned-binaries.tsv"
        self.log = self.base / "curl.log"
        self.sources_file = self.base / "sources.json"
        fakebin = self.base / "fakebin"
        fakebin.mkdir()
        curl = fakebin / "curl"
        curl.write_text(FAKE_CURL)
        curl.chmod(0o755)
        self.env = dict(
            os.environ,
            HOME=str(self.home),
            PATH=f"{fakebin}:{os.environ['PATH']}",
            CURL_LOG=str(self.log),
            CURL_SOURCES=str(self.sources_file),
        )
        for key in (
            "BWS_ACCESS_TOKEN",
            "OP_SERVICE_ACCOUNT_TOKEN",
            "FLEET_AGENT",
            "TS_STATE",
        ):
            self.env.pop(key, None)
        fleet = self.home / ".local/share/muse-bootstrap/fleet/fleet"
        fleet.parent.mkdir(parents=True)
        fleet.write_bytes(FLEET)
        fleet.chmod(0o755)
        self.installed = {
            name: f"#!/bin/sh\necho fixture-{name}\n".encode()
            for name in ("bws", "restic", "tailscale", "tailscaled")
        }
        self.rows = []
        self.sources = {}
        for name, fmt in (("bws", "zip"), ("restic", "bz2"), ("tailscale", "tgz")):
            artifact = self.base / f"fixture.{fmt}"
            if fmt == "zip":
                with zipfile.ZipFile(artifact, "w") as archive:
                    archive.writestr("bws", self.installed[name])
            elif fmt == "bz2":
                artifact.write_bytes(bz2.compress(self.installed[name]))
            else:
                with tarfile.open(artifact, "w:gz") as archive:
                    for binary in ("tailscale", "tailscaled"):
                        info = tarfile.TarInfo(f"tailscale_9.8.7/{binary}")
                        info.size = len(self.installed[binary])
                        info.mode = 0o755
                        archive.addfile(info, io.BytesIO(self.installed[binary]))
            url = f"https://fixtures.invalid/9.8.7/{name}.{fmt}"
            self.sources[url] = str(artifact)
            row = [
                name,
                "9.8.7",
                url,
                hashlib.sha256(artifact.read_bytes()).hexdigest(),
                fmt,
                "--version",
            ]
            self.rows.append(row)
            if name == "tailscale":
                self.rows.append(["tailscaled", *row[1:]])
        self.save_table()

    def save_table(self):
        self.table.write_text(
            HEADER + "".join("\t".join(row) + "\n" for row in self.rows)
        )
        self.sources_file.write_text(json.dumps(self.sources))

    def run_bootstrap(self, *args):
        return subprocess.run(
            ["bash", str(self.script), *args],
            env=self.env,
            text=True,
            capture_output=True,
            timeout=20,
        )

    def downloads(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def assert_installed(self):
        for name, content in self.installed.items():
            binary = self.home / ".local/share/muse-bootstrap/bin" / name
            self.assertEqual(binary.read_bytes(), content)
            self.assertTrue(os.access(binary, os.X_OK))

    def test_table_mutation_drives_urls_hashes_and_installed_bytes(self):
        result = self.run_bootstrap("--only", "tools")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            self.downloads(), [row[2] for row in self.rows if row[0] != "tailscaled"]
        )
        self.assert_installed()

    def test_invalid_table_fails_before_any_artifact_download(self):
        original = [row[:] for row in self.rows]
        mutations = {
            "sha": lambda rows: rows[0].__setitem__(3, "not-a-checksum"),
            "missing": lambda rows: rows.pop(),
            "duplicate": lambda rows: rows.append(rows[0][:]),
            "format": lambda rows: rows[0].__setitem__(4, "tgz"),
            "http": lambda rows: rows[0].__setitem__(
                2, "http://fixtures.invalid/bws.zip"
            ),
            "empty-version": lambda rows: rows[0].__setitem__(1, ""),
        }
        for index in range(len(original)):
            mutations[f"missing-{index}"] = lambda rows, index=index: rows.pop(index)
            mutations[f"format-{index}"] = lambda rows, index=index: rows[
                index
            ].__setitem__(4, "raw")
        for checksum in ("", "-", "a" * 63, "a" * 65, "g" * 64, "A" * 64):
            mutations[f"checksum-{checksum}"] = lambda rows, checksum=checksum: rows[
                0
            ].__setitem__(3, checksum)
        for field, value in (
            (1, "9.8.6"),
            (2, "https://fixtures.invalid/other.tgz"),
            (3, "a" * 64),
        ):
            mutations[f"tailscale-mismatch-{field}"] = (
                lambda rows, field=field, value=value: rows[-1].__setitem__(
                    field, value
                )
            )
        # An invalid table must be rejected before even Fleet is fetched.
        (self.home / ".local/share/muse-bootstrap/fleet/fleet").unlink()
        for name, mutate in mutations.items():
            with self.subTest(name=name):
                self.rows = [row[:] for row in original]
                mutate(self.rows)
                self.save_table()
                self.log.unlink(missing_ok=True)
                result = self.run_bootstrap("--only", "tools")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("pin", result.stderr.lower())
                self.assertEqual(self.downloads(), [])

    def test_checksum_mismatch_is_fatal(self):
        self.rows[0][3] = "0" * 64
        self.save_table()
        result = self.run_bootstrap("--only", "tools")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("sha256 mismatch", result.stderr)
        self.assertFalse((self.home / ".local/share/muse-bootstrap/bin/bws").exists())

    def test_standalone_fetches_canonical_table_then_artifacts(self):
        remote = self.base / "remote.tsv"
        self.table.rename(remote)
        self.sources[TABLE_URL] = str(remote)
        self.sources_file.write_text(json.dumps(self.sources))
        result = self.run_bootstrap("--only", "tools")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            self.downloads(),
            [TABLE_URL] + [row[2] for row in self.rows if row[0] != "tailscaled"],
        )
        self.assert_installed()
        self.assertFalse(
            self.table.exists(), "standalone download must not write beside script"
        )

    def test_unavailable_standalone_table_fails_closed(self):
        self.table.unlink()
        result = self.run_bootstrap("--only", "tools")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.downloads(), [TABLE_URL])

    def test_help_non_tools_and_invalid_args_never_fetch_table(self):
        self.table.unlink()
        for args, code in (
            (("--help",), 0),
            (("--only", "tailnet,fleet"), 0),
            (("--only", "oops"), 2),
            (("--only",), 2),
            (("--unknown",), 2),
            (("--only", "tools", "--skip", "check"), 2),
        ):
            with self.subTest(args=args):
                result = self.run_bootstrap(*args)
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertEqual(self.downloads(), [])


if __name__ == "__main__":
    unittest.main()
