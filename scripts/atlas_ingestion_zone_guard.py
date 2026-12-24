#!/usr/bin/env python3
"""Atlas external-content ingestion zone guard (#6052).

Three zones gate what the corpus may store and serve: our own
repos (ingest freely), external repos Drew participated in
(private personal search, no redistribution), and external
public repos generally (private personal search only; serving
others or redistributing is not defensible). Factual metadata
is always safe. Until the posture is ratified, ingestion beyond
metadata waits on the decision.
"""

ZONES = ("own", "external-participated", "external-public")
KINDS = ("full-text", "snippet", "metadata")


def judge_ingest(zone, kind, redistribute=False, ratified=False):
    if zone not in ZONES:
        return "unknown-zone", "zone %r is not one of the three" % (zone,)
    if kind not in KINDS:
        return "unknown-kind", "kind %r is not storable content" % (kind,)
    if kind == "metadata":
        return "ok", ""
    if not ratified:
        return "unratified", ("zone posture not ratified; %s beyond "
                              "metadata waits on the decision" % kind)
    if zone == "own":
        return "ok", ""
    if redistribute:
        return "redistribution", ("%s content from %s must not be "
                                  "redistributed or served to others"
                                  % (kind, zone))
    return "private-only", ""


def _self_check():
    assert judge_ingest("own", "full-text", ratified=True)[0] == "ok"
    assert judge_ingest("external-public", "metadata")[0] == "ok"
    assert judge_ingest("external-public", "full-text")[0] == "unratified"
    assert judge_ingest("external-participated", "full-text",
                        redistribute=True, ratified=True)[0] == "redistribution"
    assert judge_ingest("external-public", "snippet",
                        ratified=True)[0] == "private-only"
    assert judge_ingest("mars", "metadata")[0] == "unknown-zone"
    print("atlas_ingestion_zone_guard self-check ok")


if __name__ == "__main__":
    _self_check()
