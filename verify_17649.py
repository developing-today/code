import os, re, sys
root = 'pkgs/mcpx/docs'
text = open(os.path.join(root, 'SUMMARY.md')).read()
listed = set(re.findall(r'\(([^)]+\.md)\)', text))
ondisk = set()
for dp, _, fns in os.walk(root):
    for fn in fns:
        if fn.endswith('.md'):
            ondisk.add(os.path.relpath(os.path.join(dp, fn), root))
unlisted = sorted(ondisk - listed - {'SUMMARY.md'})
changes = sorted(f for f in unlisted if f.startswith('changes/'))
adapters = sorted(f for f in unlisted if f.startswith('adapters/'))
print('unlisted total:', len(unlisted))
print('changes fragments:', len(changes))
print('adapters records:', len(adapters))
print('other unlisted:', [f for f in unlisted if not f.startswith(('changes/', 'adapters/'))])
print('listed missing on disk:', sorted(listed - ondisk))
for name, pat in [('decisions', 'decisions/[0-9]*.md'), ('spec', 'spec/*.md'),
                  ('compare', 'compare/*.md'), ('register', 'compare/register/*.md'),
                  ('audit', 'audit/*.md')]:
    import glob
    print(name, len(glob.glob(os.path.join(root, pat))))
cov = open(os.path.join(root, 'coverage.md')).read()
assert 'nine `changes/`' in cov, 'coverage.md does not say nine changes'
assert 'four `adapters/`' in cov, 'coverage.md does not say four adapters'
assert len(changes) == 9 and len(adapters) == 4 and len(unlisted) == 13
print('VERIFY_OK')
