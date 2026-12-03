import re, sys, tomllib, pathlib
root = pathlib.Path('pkgs/id/book')
inv = tomllib.load(open(root/'research/idea-inventory.toml','rb'))
ids = [i['id'] for i in inv['idea']]
assert len(ids) == len(set(ids)), 'duplicate IDEA ids'
nums = [int(x.split('-')[1]) for x in ids]
assert nums == sorted(nums), 'ids not in ascending order'
assert ids[-8:] == [f'IDEA-{n:04d}' for n in range(484,492)], f'track I tail wrong: {ids[-8:]}'
summary = (root/'SUMMARY.md').read_text()
assert 'research/research-gaps.md' in summary, 'SUMMARY link missing'
chap = (root/'research/research-gaps.md').read_text()
for target in ['lifecycle.md','research-clients.md']:
    assert (root/'research'/target).exists(), f'missing link target {target}'
    assert target in chap, f'chapter does not reference {target}'
print(f'VERIFY_OK entries={len(ids)} last={ids[-1]} summary_link=yes chapter_bytes={len(chap)}')
