#!/usr/bin/env python3
"""Fleet-CA generators & format adapters guard (#9162).

One CSPRNG pipeline for passwords/tokens/passphrases/IDs with
policy+entropy validation and uniform sampling; nonstandard ID
encodings marked; secrets never in argv/logs; public/private
outputs separate; SSH native formats with guarded two-stage
rotation + rollback/lockout prevention, SSH CA distinct from
X.509; iroh native key, never pretended X.509; #9155 design
gate: no production generation/rotation.
"""

ENCODINGS = (
    "base16",
    "base36",
    "base58",
    "base62",
    "base64",
    "base64url",
    "base85",
    "base91",
    "base122",
    "base32768",
)


def evaluate(s):
    f = []
    if not s.get("csprng_source"):
        f.append("no-csprng-source")
    if not s.get("uniform_sampling"):
        f.append("biased-sampling")
    if not s.get("entropy_floor_checked"):
        f.append("entropy-floor-unchecked")
    for e in s.get("encodings") or []:
        if e not in ENCODINGS:
            f.append("unknown-encoding:" + e)
    if s.get("nonstandard_encoding_unmarked"):
        f.append("nonstandard-encoding-unmarked")
    if s.get("secret_in_argv_or_log"):
        f.append("secret-in-argv-or-log")
    if not s.get("public_private_separated"):
        f.append("public-private-not-separated")
    if s.get("ssh_rotation") and not s.get("rollback_and_lockout_guard"):
        f.append("ssh-rotation-without-rollback")
    if s.get("ssh_ca_conflated_with_x509"):
        f.append("ssh-ca-conflated-with-x509")
    if s.get("iroh_presented_as_x509"):
        f.append("iroh-presented-as-x509")
    if s.get("production_generation_under_gate"):
        f.append("production-under-design-gate")
    return f


OK = {
    "csprng_source": True,
    "uniform_sampling": True,
    "entropy_floor_checked": True,
    "encodings": list(ENCODINGS),
    "nonstandard_encoding_unmarked": False,
    "secret_in_argv_or_log": False,
    "public_private_separated": True,
    "ssh_rotation": True,
    "rollback_and_lockout_guard": True,
    "ssh_ca_conflated_with_x509": False,
    "iroh_presented_as_x509": False,
    "production_generation_under_gate": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "secret-in-argv-or-log" in evaluate(dict(OK, secret_in_argv_or_log=True))
    print("fleet_ca_generator_adapter_guard self-check OK")


if __name__ == "__main__":
    _self_check()
