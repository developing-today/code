#!/usr/bin/env bash
cd "$(dirname "$0")"
echo VERIFY_17739_START
python3 -c "import json; d=json.load(open('.github/test-suite-registry.json')); unc=sum(1 for s in d['suites'] if s.get('status') in ('uncovered','uncovered-in-fact')); print('suites', len(d['suites']), 'uncovered_rows', unc, 'recorded', d['uncovered_count']); assert unc==d['uncovered_count']==36; ids=[s['id'] for s in d['suites']]; assert len(ids)==len(set(ids)), 'dup ids'; print('REGISTRY_JSON_OK')"
bash .github/scripts/check-suite-registry.test.sh 2>&1 | tail -3
bash .github/scripts/check-suite-registry.sh . > registry-check-out.txt 2>&1 || true
head -1 registry-check-out.txt
grep "scripts/tests" registry-check-out.txt && echo "SCRIPTS_VIOLATIONS_PRESENT" || echo "NO_SCRIPTS_TESTS_VIOLATIONS"
echo VERIFY_17739_DONE
