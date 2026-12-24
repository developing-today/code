"""Rust asm! audit tests (#27485). Oracle: Rust Reference inline asm."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_asm_audit.py"
spec = importlib.util.spec_from_file_location("rust_asm_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class AsmAuditTest(unittest.TestCase):
    def test_pure_requires_nomem_or_readonly(self):
        bad = mod.audit_asm('"nop", options(pure)')
        self.assertEqual(len(bad), 1)
        self.assertIn("pure requires", bad[0])
        self.assertEqual(mod.audit_asm('"nop", options(pure, nomem)'), [])
        self.assertEqual(
            mod.audit_asm('"nop", options(pure, readonly)'), [])

    def test_noreturn_forbids_outputs(self):
        bad = mod.audit_asm('"ud2", out(reg) _, options(noreturn)')
        self.assertTrue(any("noreturn" in v for v in bad))
        self.assertEqual(
            mod.audit_asm('"ud2", options(noreturn)'), [])

    def test_raw_forbids_operands(self):
        bad = mod.audit_asm('"mov {x}, 1", x = in(reg) 1, options(raw)')
        self.assertTrue(any("raw" in v for v in bad))
        self.assertEqual(mod.audit_asm('"nop", options(raw)'), [])

    def test_clobber_abi_requires_explicit_output_registers(self):
        bad = mod.audit_asm(
            '"call f", out(reg) _, clobber_abi("C")')
        self.assertTrue(any("clobber_abi" in v for v in bad))
        self.assertEqual(mod.audit_asm(
            '"call f", out("rax") _, clobber_abi("C")'), [])
        # Inputs may still use register classes.
        self.assertEqual(mod.audit_asm(
            '"call f", in(reg) 1, lateout("rax") _, clobber_abi("C")'),
            [])

    def test_preserves_flags_rejects_flag_instructions(self):
        bad = mod.audit_asm('"add {x}, 1", x = inout(reg) v, '
                            'options(preserves_flags)')
        self.assertTrue(any("preserves_flags" in v for v in bad))
        bad = mod.audit_asm('"syscall", options(preserves_flags)')
        self.assertTrue(any("syscall" in v for v in bad))
        self.assertEqual(mod.audit_asm(
            '"mov {x}, 1", x = out(reg) _, options(preserves_flags)'),
            [])

    def test_nostack_rejects_stack_instructions(self):
        for tmpl in ('"push rax"', '"call f"', '"sub rsp, 8"'):
            bad = mod.audit_asm(tmpl + ", options(nostack)")
            self.assertTrue(any("nostack" in v for v in bad), tmpl)
        self.assertEqual(mod.audit_asm('"nop", options(nostack)'), [])

    def test_audit_source_reports_lines(self):
        src = ("fn f() {\n"
               "    unsafe { asm!(\"nop\", options(pure)) }\n"
               "    unsafe { asm!(\"nop\", options(pure, nomem)) }\n"
               "}\n")
        findings = mod.audit_source(src)
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0][0], 2)


if __name__ == "__main__":
    unittest.main()
