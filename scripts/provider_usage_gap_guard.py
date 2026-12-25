#!/usr/bin/env python3
"""Provider usage gap guard (#1241).

Unknown usage must render as unknown, never as zero/free; an account
that was never checked is a distinct finding from one checked empty.
"""


def evaluate(
    *,
    account_checked,
    models_surfaced,
    catalog_models,
    usage_known,
    usage_rendered_zero,
):
    findings = []
    if not account_checked:
        findings.append(
            "account-unchecked: provider account never probed; empty list proves nothing"
        )
    elif catalog_models > 0 and models_surfaced == 0:
        findings.append("models-not-surfaced: catalog nonempty but picker shows none")
    if not usage_known and usage_rendered_zero:
        findings.append("unknown-usage-as-zero: unmetered usage rendered as 0/free")
    if usage_known and catalog_models == 0:
        findings.append(
            "usage-without-catalog: usage reported for a provider with no models"
        )
    return findings


def _self_check():
    assert (
        evaluate(
            account_checked=True,
            models_surfaced=3,
            catalog_models=3,
            usage_known=True,
            usage_rendered_zero=False,
        )
        == []
    )
    assert evaluate(
        account_checked=False,
        models_surfaced=0,
        catalog_models=0,
        usage_known=False,
        usage_rendered_zero=True,
    )
    print("provider_usage_gap_guard self-check ok")


if __name__ == "__main__":
    _self_check()
