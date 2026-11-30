import subprocess, re, posixpath, sys
def show(p): return subprocess.run(['git','show',f'HEAD:{p}'],capture_output=True,text=True).stdout
files = subprocess.run(['git','ls-tree','-r','--name-only','HEAD'],capture_output=True,text=True).stdout.splitlines()
summaries=[f for f in files if f.endswith('book/SUMMARY.md') and not f.startswith('doc/')]
bad=0
for s in summaries:
    root=s[:-len('SUMMARY.md')]
    book=[f for f in files if f.startswith(root) and f.endswith('.md')]
    links=re.findall(r'\]\(([^)]+)\)',show(s))
    linked=set()
    for l in links:
        l=l.split('#')[0]
        if not l or '://' in l: continue
        linked.add(posixpath.normpath(posixpath.join(root,l)))
    missing=[f for f in book if f not in linked and f!=s]
    dead=[l for l in linked if l not in files]
    print(f"{root} files={len(book)} unlisted={len(missing)} dead={len(dead)}")
    bad+=len(missing)+len(dead)
print('VERIFY_OK' if bad==0 else 'VERIFY_FAIL')
sys.exit(0 if bad==0 else 1)
