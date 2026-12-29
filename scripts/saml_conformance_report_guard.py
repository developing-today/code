#!/usr/bin/env python3
"""SAML S2 conformance: route recorded (public SAMLtest.id or local downloadable SP, with why); metadata uploaded; SP-initiated SSO validation completed; full harness report posted on issue; every finding fixed or dispositioned with reason; local S1 suite still green; negative suite extended with harness findings. (#13794)."""


def evaluate(s):
    f = []
    if not s.get("route_recorded_with_reason"):
        f.append("conformance-route-unrecorded")
    if not s.get("metadata_uploaded"):
        f.append("metadata-not-uploaded")
    if not s.get("sp_initiated_sso_validated"):
        f.append("sp-sso-not-validated")
    if not s.get("full_report_posted"):
        f.append("validation-report-missing")
    if not s.get("findings_fixed_or_dispositioned"):
        f.append("findings-undispositioned")
    if not s.get("local_suite_green"):
        f.append("local-suite-red")
    if not s.get("negative_suite_extended"):
        f.append("negative-suite-not-extended")
    if s.get("pass_claimed_without_report"):
        f.append("pass-claimed-without-report")
    return f


OK = {
    "route_recorded_with_reason": True,
    "metadata_uploaded": True,
    "sp_initiated_sso_validated": True,
    "full_report_posted": True,
    "findings_fixed_or_dispositioned": True,
    "local_suite_green": True,
    "negative_suite_extended": True,
    "pass_claimed_without_report": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "conformance-route-unrecorded" in evaluate(
        dict(OK, route_recorded_with_reason=False)
    )
    print("saml_conformance_report_guard self-check OK")


if __name__ == "__main__":
    _self_check()
