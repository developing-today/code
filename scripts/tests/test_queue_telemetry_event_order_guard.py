import sys, unittest
sys.path.insert(0, 'scripts')
from queue_telemetry_event_order_guard import Event, validate


def sound():
    return [Event('t1', 'claimed', 1, 10), Event('t1', 'stamped', 2, 11),
            Event('t1', 'completed', 3, 20)]


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate(sound()), [])

    def test_completion_before_claim(self):
        ev = [Event('t1', 'claimed', 1, 10), Event('t1', 'completed', 2, 5)]
        self.assertTrue(any('before claim' in x for x in validate(ev)))

    def test_duplicate_terminal(self):
        ev = sound() + [Event('t1', 'failed', 4, 30)]
        self.assertTrue(any('duplicate terminal' in x for x in validate(ev)))

    def test_stamp_after_completion(self):
        ev = sound() + [Event('t1', 'stamped', 4, 30)]
        self.assertTrue(any('after completion' in x for x in validate(ev)))

    def test_sequence_out_of_order(self):
        ev = [Event('t1', 'claimed', 2, 10), Event('t1', 'completed', 1, 20)]
        self.assertTrue(any('out of order' in x for x in validate(ev)))

    def test_terminal_without_claim(self):
        ev = [Event('t1', 'completed', 1, 20)]
        self.assertTrue(any('without preceding claim' in x
                            for x in validate(ev)))

    def test_two_tasks_independent(self):
        ev = sound() + [Event('t2', 'claimed', 1, 10),
                        Event('t2', 'failed', 2, 20)]
        self.assertEqual(validate(ev), [])

    def test_negative_time(self):
        ev = [Event('t1', 'claimed', 1, -1), Event('t1', 'completed', 2, 20)]
        self.assertTrue(any('negative' in x for x in validate(ev)))


if __name__ == '__main__':
    unittest.main()
