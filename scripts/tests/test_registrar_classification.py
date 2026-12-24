import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from registrar_classification import *


def d(**kw):
    x = {"name": "a.example", "registrar": "porkbun", "dns_host": "porkbun"}
    x.update(kw)
    return x


class T(unittest.TestCase):
    def test_default_stay_porkbun(self):
        self.assertEqual(classify(d())["recommendation"], "stay-porkbun")

    def test_dns_move_keeps_registrar(self):
        self.assertEqual(
            classify(d(needs_cloudflare_features=True))["recommendation"],
            "move-dns-cloudflare",
        )

    def test_full_transfer_needs_lockin_accepted(self):
        self.assertEqual(
            classify(d(transfer_benefit=True))["recommendation"], "stay-porkbun"
        )

    def test_full_transfer_with_acceptance(self):
        self.assertEqual(
            classify(d(transfer_benefit=True, lock_in_accepted=True))["recommendation"],
            "full-transfer",
        )

    def test_missing_registrar_refused(self):
        with self.assertRaises(ClassificationError):
            classify({"name": "a.example", "dns_host": "porkbun"})

    def test_duplicate_register_refused(self):
        with self.assertRaises(ClassificationError):
            classification([d(), d()])

    def test_no_execution_without_drew_pick(self):
        rows = classification([d(needs_cloudflare_features=True)])
        self.assertEqual(ready_to_execute(rows), [])
        rows = classification(
            [d(needs_cloudflare_features=True, drew_pick="move-dns-cloudflare")]
        )
        self.assertEqual(ready_to_execute(rows), ["a.example"])


if __name__ == "__main__":
    unittest.main()
