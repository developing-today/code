#!/usr/bin/env python3
"""Offline receipt oracle. CLI: [--self-test]; no other arguments accepted.

Parse strictly before file reads. No network, subprocesses or writes. Default
prints the reproducible reconciliation JSON; --self-test exercises set invariants.
Historical audit judgments are inputs, not independently re-audited here.
"""
import argparse
import collections
import json
from pathlib import Path
import random
import re

ALLOWED = {
    'audit:complete', 'audit:partial', 'audit:gap-filed',
    'audit:bug-filed', 'audit:completed-later', 'audit:no-issue',
}
RECOVERY = {309: 7451681459, 310: 7451332276, 311: 7451260178}
PR_CELL = re.compile(r'(?:/pull/|#|\[)(\d+)')
LABEL = re.compile(r'audit:[a-z-]+')


def differences(expected, actual):
    """Oracle: mathematical set difference plus occurrence multiplicity."""
    expected = list(expected)
    counts = collections.Counter(actual)
    return {
        'missing': sorted(set(expected) - counts.keys()),
        'unexpected': sorted(counts.keys() - set(expected)),
        'duplicates': sorted(n for n, count in counts.items() if count > 1),
    }


def parse_rows(comment):
    rows = []
    for line in comment['body'].splitlines():
        cells = line.split('|')
        if len(cells) < 6:
            continue
        number = PR_CELL.search(cells[1])
        verdicts = LABEL.findall(cells[3])
        if not number or not verdicts:
            continue
        assert len(verdicts) == 1 and verdicts[0] in ALLOWED, line
        assert cells[2].strip() and cells[4].strip(), line
        rows.append({
            'pr': int(number[1]),
            'spawning_issue': cells[2].strip(),
            'verdict': verdicts[0],
            'comparison': '|'.join(cells[4:-1]).strip(),
            'receipt_url': comment['html_url'],
            'comment_id': comment['id'],
            'source_row': line,
        })
    return rows


def self_test():
    # Property oracle: independent membership/count definitions; seeded so the
    # same 1,000 arbitrary inputs reproduce on every seat, without dependencies.
    rng = random.Random(27768)
    for _ in range(1000):
        expected = rng.sample(range(80), rng.randrange(1, 40))
        actual = rng.choices(range(80), k=rng.randrange(1, 90))
        result = differences(expected, actual)
        assert result['missing'] == sorted(n for n in expected if n not in actual)
        assert result['unexpected'] == sorted({n for n in actual if n not in expected})
        assert result['duplicates'] == sorted({n for n in actual if actual.count(n) > 1})
        shuffled = actual.copy()
        rng.shuffle(shuffled)
        assert differences(expected, shuffled) == result
    assert differences([1, 2], [1, 2]) == dict(missing=[], unexpected=[], duplicates=[])
    assert differences([1, 2], [1, 1, 3]) == dict(missing=[2], unexpected=[3], duplicates=[1])
    assert differences(iter([1, 2]), [1, 1, 3]) == dict(missing=[2], unexpected=[3], duplicates=[1])
    print('PASS: 1,000 seeded set/multiplicity/permutation property cases and controls')


def reconcile():
    here = Path(__file__).resolve().parent
    root = here.parents[2]
    prior = root / 'doc/2026-12-06T04-02-00Z_report_audit7-opencode-final11/supplements'
    load = lambda path: json.loads(path.read_text())
    task = load(prior / 'task21608.json')['task']
    expected = task['payload']['slice']['pr_numbers']
    assert len(expected) == len(set(expected)) == 250
    old = load(prior / 'reconciliation-final.json')
    comments = load(here / 'tracker-comments.json')
    tracker = load(here / 'tracker.json')
    assert len(comments) == tracker['comments'], 'incomplete tracker pagination'
    by_id = {c['id']: c for c in comments}
    assert len(by_id) == len(comments), 'duplicate tracker comments'
    old_ids = {int(url.rsplit('-', 1)[-1]) for urls in old['receipt_rows'].values() for url in urls}
    previous = [row for cid in sorted(old_ids) for row in parse_rows(by_id[cid])]
    assert differences(map(int, old['receipt_rows']), [r['pr'] for r in previous]) == dict(missing=[], unexpected=[], duplicates=[])
    assert len(previous) == old['source_backed_row_count'] == 192
    rows = previous.copy()
    groups = {'prior': [r['pr'] for r in previous]}
    for slice_number, cid in RECOVERY.items():
        packet = load(prior / f'packet{slice_number}.json')['payload']['slice']['pr_numbers']
        recovered = parse_rows(by_id[cid])
        check = differences(packet, [r['pr'] for r in recovered])
        assert check == dict(missing=[], unexpected=[], duplicates=[]), (slice_number, check)
        groups[str(slice_number)] = [r['pr'] for r in recovered]
        rows.extend(recovered)
    diff = differences(expected, [r['pr'] for r in rows])
    assert diff == dict(missing=[], unexpected=[], duplicates=[]), diff
    recovery = [n for key, nums in groups.items() if key != 'prior' for n in nums]
    assert set(recovery) == set(old['remaining_receipt_gap'])
    assert not set(recovery).intersection(groups['prior'])
    live = load(here / 'live-labels.json')
    assert not live.get('errors'), live.get('errors')
    pulls = live['data']['repository']
    assert set(pulls) == {f'p{n}' for n in expected}
    label_errors = []
    for row in rows:
        pull = pulls[f'p{row["pr"]}']
        assert pull['number'] == row['pr'] and pull['state'] == 'MERGED' and pull['mergedAt']
        assert pull['labels']['totalCount'] == len(pull['labels']['nodes']), 'truncated labels'
        outcomes = sorted(l['name'] for l in pull['labels']['nodes'] if l['name'] in ALLOWED)
        row['live_outcomes'] = outcomes
        if outcomes != [row['verdict']]:
            label_errors.append(row['pr'])
    assert not label_errors, label_errors
    return {
        'oracle': 'Frozen task21608 IDs; canonical source rows selected by prior192 index plus packet309/310/311; live merged PR exact-one allowed outcome matching each verdict.',
        'expected_count': len(expected), 'receipt_occurrences': len(rows),
        'unique_receipts': len({r['pr'] for r in rows}), **diff,
        'prior_recovery_overlap': [], 'label_errors': label_errors,
        'exact_one_matching_labels': len(rows),
        'outcomes': dict(sorted(collections.Counter(r['verdict'] for r in rows).items())),
        'group_counts': {key: len(nums) for key, nums in groups.items()},
        'groups': groups,
        'rows': sorted(rows, key=lambda row: row['pr']),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--self-test', action='store_true')
    args = parser.parse_args()
    if args.self_test:
        self_test()
    else:
        print(json.dumps(reconcile(), indent=2) + '\n', end='')


if __name__ == '__main__':
    main()
