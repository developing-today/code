import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phase14_plan_ladder_guard import Theme, validate


def make(**kw):
    base = dict(theme_id="x1")
    base.update(kw)
    return Theme(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_ladder_v1_to_v4_filed(self):
        self.assertTrue(validate([make(ladder_v1_to_v4_filed=False)]))

    def test_local_first_preserved(self):
        self.assertTrue(validate([make(local_first_preserved=False)]))

    def test_self_host_fully_usable(self):
        self.assertTrue(validate([make(self_host_fully_usable=False)]))

    def test_direct_peer_transfer_where_possible(self):
        self.assertTrue(validate([make(direct_peer_transfer_where_possible=False)]))

    def test_hosted_is_backstop_not_requirement(self):
        self.assertTrue(validate([make(hosted_is_backstop_not_requirement=False)]))

    def test_operator_openness_choice_respected(self):
        self.assertTrue(validate([make(operator_openness_choice_respected=False)]))

    def test_first_class_clients(self):
        self.assertTrue(validate([make(first_class_clients=False)]))


if __name__ == "__main__":
    unittest.main()
