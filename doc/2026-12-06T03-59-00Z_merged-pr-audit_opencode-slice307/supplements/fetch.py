import json, subprocess, pathlib, concurrent.futures, re

root = pathlib.Path(__file__).parent
nums = json.load(open(root / "task27725.json"))["task"]["payload"]["slice"][
    "pr_numbers"
]


def get(path, name):
    p = root / (name + ".json")
    if p.exists():
        return json.load(open(p))
    r = subprocess.run(
        ["fleet", "gh", "api", path], capture_output=True, text=True, check=True
    )
    d = json.loads(r.stdout)
    p.write_text(json.dumps(d, indent=2))
    return d


def one(n):
    repo = "developing-today-forks/opencode"
    p = get(f"repos/{repo}/pulls/{n}", f"pr-{n}")
    fs = []
    page = 1
    while True:
        a = get(
            f"repos/{repo}/pulls/{n}/files?per_page=100&page={page}",
            f"files-{n}-{page}",
        )
        fs += a
        if len(a) < 100:
            break
        page += 1
    assert len(fs) == p["changed_files"], (n, len(fs), p["changed_files"])
    assert all("patch" in f for f in fs), (n, "missing patch")
    get(f"repos/{repo}/issues/{n}/comments?per_page=100", f"pr-comments-{n}")
    return n


with concurrent.futures.ThreadPoolExecutor(max_workers=5) as ex:
    print(list(ex.map(one, nums)))
for n in nums:
    p = json.load(open(root / f"pr-{n}.json"))
    print(n, p["title"], p["body"])
