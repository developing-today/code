import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import rustc_hardening_profile_audit as audit


class HardeningProfileTest(unittest.TestCase):
    def test_elf_full_relro_known_linker_passes(self):
        self.assertEqual(
            audit.validate_profile(
                "x86_64-unknown-linux-gnu",
                ["-C", "relro-level=full"],
                linker="ld.lld",
            ),
            [],
        )

    def test_msvc_cfg_passes(self):
        self.assertEqual(
            audit.validate_profile(
                "x86_64-pc-windows-msvc",
                ["-Ccontrol-flow-guard=on"],
                linker="link.exe",
            ),
            [],
        )

    def test_relro_on_pe_and_macho_rejected(self):
        for target in ("x86_64-pc-windows-msvc", "aarch64-apple-darwin"):
            findings = audit.validate_profile(
                target, ["-C", "relro-level=full"], hardened=False
            )
            self.assertTrue(
                any("ELF" in f for f in findings), target
            )

    def test_cfg_off_msvc_rejected(self):
        findings = audit.validate_profile(
            "x86_64-unknown-linux-gnu",
            ["-C", "relro-level=full", "-C", "control-flow-guard=on"],
        )
        self.assertTrue(any("MSVC" in f for f in findings))

    def test_hardened_profile_requires_matching_flag(self):
        self.assertTrue(
            audit.validate_profile("x86_64-unknown-linux-musl", [])
        )
        self.assertTrue(
            audit.validate_profile(
                "x86_64-pc-windows-msvc",
                ["-C", "control-flow-guard=off"],
            )
        )

    def test_unknown_linker_must_be_declared(self):
        findings = audit.validate_profile(
            "x86_64-unknown-linux-gnu",
            ["-C", "relro-level=full"],
            linker="my-custom-ld",
        )
        self.assertTrue(any("declare" in f for f in findings))
        self.assertEqual(
            audit.validate_profile(
                "x86_64-unknown-linux-gnu",
                ["-C", "relro-level=full"],
                linker="my-custom-ld",
                linker_supports_relro=True,
            ),
            [],
        )

    def test_contradictory_link_args_rejected(self):
        findings = audit.validate_profile(
            "x86_64-unknown-linux-gnu",
            [
                "-C", "relro-level=full",
                "-C", "link-arg=-Wl,-z,norelro",
            ],
            linker="ld.bfd",
        )
        self.assertTrue(any("undoes" in f for f in findings))
        findings = audit.validate_profile(
            "x86_64-pc-windows-msvc",
            [
                "-C", "control-flow-guard=on",
                "-C", "link-arg=/GUARD:NO",
            ],
            linker="link.exe",
        )
        self.assertTrue(any("undoes" in f for f in findings))

    def test_bad_value_and_unknown_target(self):
        findings = audit.validate_profile(
            "x86_64-unknown-linux-gnu",
            ["-C", "relro-level=total"],
            hardened=False,
        )
        self.assertTrue(any("full/partial/off" in f for f in findings))
        self.assertTrue(
            audit.validate_profile("mystery-target", [])
        )
        self.assertEqual(audit.target_format("wasm32-wasip1"), "wasm")


if __name__ == "__main__":
    unittest.main()
