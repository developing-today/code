import sys, unittest
sys.path.insert(0,'scripts')
import boot_timer_restore_guard as g

class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate({**g.GOOD,**{}}), [])
    def test_required_disabled(self):
        self.assertEqual(g.validate({**g.GOOD,**{'required_timers':[{'name':'a.timer','enabled':False,'active':False}]}}), ['required-timer-not-enabled:a.timer'])
    def test_required_inactive(self):
        self.assertEqual(g.validate({**g.GOOD,**{'required_timers':[{'name':'a.timer','enabled':True,'active':False}]}}), ['required-timer-not-active:a.timer'])
    def test_retired_resurrected(self):
        self.assertEqual(g.validate({**g.GOOD,**{'retired_timers':[{'name':'old.timer','enabled':True,'active':False}]}}), ['retired-timer-resurrected:old.timer'])
    def test_bad_order(self):
        self.assertEqual(g.validate({**g.GOOD,**{'restore_order':'ensure-last'}}), ['restore-order-unsafe'])
    def test_tmp_staging(self):
        self.assertEqual(g.validate({**g.GOOD,**{'staging_path':'/tmp/lane'}}), ['staging-on-tmpfs'])
    def test_cap_over(self):
        self.assertEqual(g.validate({**g.GOOD,**{'staging_cap_bytes':3000000000}}), ['staging-cap-over-bound'])
    def test_prune_unlanded(self):
        self.assertEqual(g.validate({**g.GOOD,**{'prune_unlanded_staging':True}}), ['prune-may-delete-unlanded'])

if __name__=='__main__':
    unittest.main()
