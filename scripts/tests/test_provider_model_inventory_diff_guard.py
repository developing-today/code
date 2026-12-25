import sys, unittest
sys.path.insert(0, 'scripts')
from provider_model_inventory_diff_guard import Inventory, validate


def base(**kw):
    d = dict(provider='provider-x')
    d.update(kw)
    return Inventory(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_vanished_unwarned(self):
        self.assertTrue(any('vanished without warning' in x for x in
                            validate([base(models=('model-a',),
                                           vanished_warned=False)])))

    def test_vanished_warned_ok(self):
        self.assertEqual(validate([base(models=('model-a',))]), [])

    def test_empty_presented_healthy(self):
        self.assertTrue(any('empty model inventory' in x for x in
                            validate([base(models=(),
                                           previous_models=())])))

    def test_unknown_provider(self):
        self.assertTrue(any('unknown provider' in x for x in
                            validate([base(known_provider=False)])))

    def test_duplicate_models(self):
        self.assertTrue(any('duplicate model' in x for x in
                            validate([base(models=('m', 'm'),
                                           previous_models=('m',))])))

    def test_stale_presented_fresh(self):
        self.assertTrue(any('stale model inventory' in x for x in
                            validate([base(age_s=99999)])))

    def test_negative_age(self):
        self.assertTrue(any('negative' in x
                            for x in validate([base(age_s=-1)])))


if __name__ == '__main__':
    unittest.main()
