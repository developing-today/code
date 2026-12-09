exec(open("fetch.py").read().split("with concurrent")[0])
issues = [1720, 1862, 1868, 1867, 1825, 1858, 1877]
for n in issues:
    p = get(f"repos/developing-today-forks/opencode/issues/{n}", f"issue-{n}")
    cs = []
    for page in range(1, 1 + (p["comments"] + 99) // 100):
        cs += get(
            f"repos/developing-today-forks/opencode/issues/{n}/comments?per_page=100&page={page}",
            f"comments-issue-{n}-{page}",
        )
    assert len(cs) == p["comments"], (n, len(cs), p["comments"])
    print("\nISSUE", n, p["body"])
    print("\nCOMMENTS", json.dumps(cs))
for n in nums[:10]:
    print("\nPR", n)
    for f in json.load(open(root / f"files-{n}-1.json")):
        print(f["filename"], f["patch"])
    print("\nPR COMMENTS", json.dumps(json.load(open(root / f"pr-comments-{n}.json"))))
