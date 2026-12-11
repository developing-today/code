import json, subprocess, pathlib, concurrent.futures

root = pathlib.Path(__file__).parent
repo = "developing-today-forks/opencode"
nums = json.load(open(root / "task27725.json"))["task"]["payload"]["slice"][
    "pr_numbers"
]
expected = {n: "audit:complete" for n in nums}
for n in [1872, 1873, 1875, 1880]:
    expected[n] = "audit:no-issue"
expected[1874] = "audit:partial"
expected[1911] = "audit:completed-later"


def run(args):
    return subprocess.run(
        ["fleet", "gh", "api", *args], check=True, capture_output=True, text=True
    ).stdout


def one(n):
    old = json.loads(run([f"repos/{repo}/issues/{n}/labels"]))
    before = [x["name"] for x in old]
    if [x for x in before if x.startswith("audit:")] != [expected[n]]:
        new = [x for x in before if not x.startswith("audit:")] + [expected[n]]
        p = root / f"labels-update-{n}.json"
        p.write_text(json.dumps({"labels": new}))
        run([f"repos/{repo}/issues/{n}/labels", "-X", "PUT", "--input", str(p)])
    got = json.loads(run([f"repos/{repo}/issues/{n}/labels"]))
    (root / f"labels-readback-{n}.json").write_text(json.dumps(got, indent=2))
    assert [x["name"] for x in got if x["name"].startswith("audit:")] == [
        expected[n]
    ], n
    return (n, expected[n])


with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
    print(list(ex.map(one, nums)))
(root / "expected-labels.json").write_text(json.dumps(expected, indent=2))
