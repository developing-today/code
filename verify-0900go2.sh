#!/usr/bin/env bash
set -euo pipefail
python3 -c "import yaml,sys; yaml.safe_load(open('.github/workflows/pm-stack-tests.yml')); print('YAML-OK')"
cd pm-stack/fleet-monitor
python3 -m unittest test_epic_close_check.py 2>&1 | tail -2
python3 -m unittest test_review_loop_checks.py 2>&1 | tail -2
cd ../..
python3 -m unittest discover -s pm-stack/alignment-handler -p 'test_handler.py' 2>&1 | tail -2
python3 -m unittest discover -s pm-stack/shared-schema -p 'test_ainventory_turso_guards.py' 2>&1 | tail -2
python3 -m unittest discover -s pm-stack/shared-schema -p 'test_orchestration_writer_args.py' 2>&1 | tail -2
python3 -m unittest discover -s pm-stack/shared-schema -p 'test_orchestration_writer_turso.py' 2>&1 | tail -2
python3 -I pm-stack/health-hooks/test_run.py | tail -1
python3 -I pm-stack/provider-usage/test_reconcile.py | tail -1
python3 -I pm-stack/scheduled-history/test_watchdog.py | tail -1
echo VERIFY-ALL-OK
