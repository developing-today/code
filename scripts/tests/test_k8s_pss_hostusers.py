import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_pss_hostusers import Workload, audit, audit_workload


def restricted(**kw):
    base = dict(
        name="w",
        pss_enforce="restricted",
        host_users=False,
        run_as_non_root=True,
        run_as_user=10001,
        allow_privilege_escalation=False,
        capabilities_drop=("ALL",),
        seccomp_profile="RuntimeDefault",
    )
    base.update(kw)
    return Workload(**base)


class T(unittest.TestCase):
    def test_restricted_userns_clean(self):
        row = audit_workload(restricted())
        self.assertTrue(row.ok)
        self.assertEqual((row.pss_profile, row.host_users), ("restricted", False))

    def test_userns_does_not_waive_run_as_non_root(self):
        row = audit_workload(restricted(run_as_non_root=None, run_as_user=0))
        self.assertIn("restricted-requires-runAsNonRoot", row.divergences)
        self.assertIn("restricted-runAsUser-0", row.divergences)

    def test_hostusers_false_incompatible_with_host_namespaces(self):
        row = audit_workload(restricted(host_network=True, host_path=True))
        self.assertIn("hostusers-false-with-hostNetwork", row.divergences)
        self.assertIn("hostusers-false-with-hostPath", row.divergences)

    def test_restricted_requires_caps_seccomp_no_priv_esc(self):
        row = audit_workload(
            restricted(
                allow_privilege_escalation=None,
                capabilities_drop=("NET_RAW",),
                seccomp_profile=None,
            )
        )
        self.assertEqual(len(row.divergences), 3)

    def test_baseline_root_without_userns_flagged(self):
        row = audit_workload(
            Workload(name="legacy", pss_enforce="baseline", run_as_user=0)
        )
        self.assertIn("runAsUser-0-without-user-namespace", row.divergences)
        self.assertTrue(row.host_users)  # unset hostUsers means true

    def test_baseline_root_inside_userns_not_host_root(self):
        row = audit_workload(
            Workload(
                name="legacy",
                pss_enforce="baseline",
                host_users=False,
                run_as_user=0,
            )
        )
        self.assertTrue(row.ok)

    def test_unknown_profile_and_audit_listing(self):
        rows = audit([Workload(name="x", pss_enforce="strict"), restricted()])
        self.assertIn("unknown-pss-profile:strict", rows[0].divergences)
        self.assertEqual([r.name for r in rows], ["x", "w"])


if __name__ == "__main__":
    unittest.main()
