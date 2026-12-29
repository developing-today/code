"""Guard for #14866 Cloudflare-first program slice records."""

EXCEPTIONS = {"atlas", "outlets", "direct-access"}


def check(slices):
    f = []
    for s in slices:
        n = s.get("name", "?")
        if s.get("exception") and s["exception"] not in EXCEPTIONS:
            f.append(f"{n}: unknown exception {s['exception']}")
        if s.get("exception"):
            if not s.get("stayed_why"):
                f.append(f"{n}: exception without stayed-why")
            continue
        if s.get("target") not in ("workers-d1", "workers"):
            f.append(f"{n}: unblocked service not on Workers+D1")
        if not s.get("moved"):
            f.append(f"{n}: moved record missing")
        if not s.get("d1_schema"):
            f.append(f"{n}: D1 schema missing")
        if s.get("deploy") != "cloudflare-versions":
            f.append(f"{n}: deploy must use Cloudflare versions")
        if not s.get("rollback"):
            f.append(f"{n}: rollback path missing")
        if s.get("rate_slowdown_substitute"):
            f.append(f"{n}: rate slowdown substituted for data-plane move")
        if s.get("blocked_on") and not s.get("blocker_truly_required"):
            f.append(f"{n}: blocked on non-required dependency")
    return f


def self_check():
    ok = [
        {
            "name": "queue",
            "target": "workers-d1",
            "moved": "state",
            "d1_schema": "q.sql",
            "deploy": "cloudflare-versions",
            "rollback": "versions",
        }
    ]
    assert check(ok) == []
    assert (
        check([{"name": "atlas", "exception": "atlas", "stayed_why": "exempt"}]) == []
    )
    assert check([{"name": "x", "target": "laptop"}])
    print("cloudflare_first_program_guard self-check ok")


if __name__ == "__main__":
    self_check()
