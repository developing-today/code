"""Guard for #9163 fleet-ca root bundle / custody (design-only)."""

ROOTS = {"ed25519", "p256", "rsa4096", "mldsa44"}
DESTS = {"encrypted-laptop", "bws-project", "onepassword-vault"}


def check(bundle):
    f = []
    roots = bundle.get("roots", [])
    if {r.get("alg") for r in roots} != ROOTS:
        f.append("root set must be exactly Ed25519/P-256/RSA-4096/ML-DSA-44")
    cross = bundle.get("cross", [])
    if len(cross) != 9:
        f.append(f"cross graph must have 9 certs, got {len(cross)}")
    for c in cross:
        if c.get("signer") == "mldsa44" and c.get("subject") != "mldsa44":
            f.append("ML-DSA root signs classical root by default")
    if bundle.get("root_certs") != 13:
        f.append("inventory must be 13 root-level certificates")
    if bundle.get("rsa2048") and not bundle.get("rsa2048_policy_gate"):
        f.append("RSA-2048 without policy gate")
    if bundle.get("pq_only_via_policy_only"):
        f.append("PQ-only claimed via cert policy alone")
    if bundle.get("implicit_signer_discovery"):
        f.append("implicit signer discovery")
    if not bundle.get("authorized_signer_source"):
        f.append("root signing without explicit authorized signer source")
    esc = set(bundle.get("escrow", []))
    if esc != DESTS:
        f.append(
            f"escrow must be exactly three approved destinations, got {sorted(esc)}"
        )
    if not bundle.get("restore_tested"):
        f.append("escrow restoration untested")
    if bundle.get("production_generation"):
        f.append("production root generation in design-only phase")
    if bundle.get("bootstrap_depends_on_recovered"):
        f.append("circular dependency: bootstrap depends on recovered service")
    return f


def self_check():
    ok = {
        "roots": [{"alg": a} for a in ROOTS],
        "cross": [{"signer": "ed25519", "subject": "mldsa44"}] * 3
        + [{"signer": "ed25519", "subject": "p256"}] * 6,
        "root_certs": 13,
        "authorized_signer_source": "explicit",
        "escrow": sorted(DESTS),
        "restore_tested": True,
    }
    assert check(ok) == [], check(ok)
    assert check({})
    print("fleet_ca_root_bundle_guard self-check ok")


if __name__ == "__main__":
    self_check()
