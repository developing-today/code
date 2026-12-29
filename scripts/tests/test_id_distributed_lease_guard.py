import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_distributed_lease_guard import validate, _good


class IdDistributedLeaseGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_absolute_expiry_flagged(self):
        self.assertTrue(
            validate(
                dict(_good(), ttl_wire="absolute-expiry", absolute_expiry_on_wire=True)
            )
        )

    def test_unsigned_flagged(self):
        self.assertTrue(validate(dict(_good(), signed=False)))

    def test_multi_round_flagged(self):
        self.assertTrue(validate(dict(_good(), negotiation_rounds=3)))

    def test_no_fencing_flagged(self):
        self.assertTrue(validate(dict(_good(), epoch_fencing_monotonic=False)))

    def test_leased_petname_flagged(self):
        self.assertTrue(
            validate(dict(_good(), scopes=_good()["scopes"] + ["local-petname"]))
        )

    def test_renew_after_expiry_flagged(self):
        self.assertTrue(validate(dict(_good(), renew_before_seconds=300)))

    def test_expired_can_act_flagged(self):
        self.assertTrue(validate(dict(_good(), expired_lease_can_act=True)))


if __name__ == "__main__":
    unittest.main()
