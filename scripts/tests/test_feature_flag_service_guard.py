import sys, unittest
sys.path.insert(0, 'scripts')
from feature_flag_service_guard import (
    FlagService, bucket, enabled_for, validate)


def base(**kw):
    d = dict(name='flags')
    d.update(kw)
    return FlagService(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_api_and_backend(self):
        findings = validate([base(api='custom', backend='jvm')])
        self.assertTrue(any('OpenFeature' in x for x in findings))
        self.assertTrue(any('Workers-runnable' in x for x in findings))

    def test_definitions_in_git_versioned(self):
        findings = validate([base(definitions_source='database',
                                  definitions_versioned=False)])
        self.assertTrue(any('not Git' in x for x in findings))
        self.assertTrue(any('not versioned' in x for x in findings))

    def test_ofrep_and_otel(self):
        findings = validate([base(ofrep_endpoint=False,
                                  otel_evaluation=False)])
        self.assertTrue(any('OFREP' in x for x in findings))
        self.assertTrue(any('OTel' in x for x in findings))

    def test_audit_every_change_with_fields(self):
        findings = validate([base(audit_every_change=False,
                                  audit_fields=('actor',))])
        self.assertTrue(any('not all audited' in x for x in findings))
        self.assertTrue(any('missing fields' in x for x in findings))

    def test_rollout_stages_monotonic(self):
        stages = (("canary", 25), ("alpha", 5), ("beta", 25),
                  ("percentage", 50))
        self.assertTrue(any('monotonic' in x for x in
                            validate([base(rollout_stages=stages)])))

    def test_kill_switch_and_inspectable(self):
        findings = validate([base(kill_switch=False,
                                  inspectable_id=False)])
        self.assertTrue(any('kill switch' in x for x in findings))
        self.assertTrue(any('both PM and ID' in x for x in findings))

    def test_bucket_deterministic_monotonic(self):
        for i in range(100):
            subject = f'subject-{i}'
            self.assertEqual(bucket('f', subject),
                             bucket('f', subject))
            self.assertTrue(0 <= bucket('f', subject) < 100)
            if enabled_for('f', subject, 10):
                self.assertTrue(enabled_for('f', subject, 50))


if __name__ == '__main__':
    unittest.main()
