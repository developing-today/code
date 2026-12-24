#!/usr/bin/env python3
"""Community localization overlay core, l10n.bundle/1 (#22030, IDEA-0641).

Pure core for signed Track B localization overlays keyed by
(app_line|app_hash, bcp47_locale): bundle manifest validation,
placeholder parity against the source catalog (a translation may not
drop or invent interpolation variables), and per-message fallback
resolution across reader-ordered overlays with attribution to the
overlay that actually supplied each message.  Signing, blob storage
and runtime wiring stay with the umbrella.
"""

import re
from dataclasses import dataclass

_LOCALE_RE = re.compile(r"^[a-z]{2,3}(-[A-Z][a-z]{3})?(-([A-Z]{2}|[0-9]{3}))?$")
_PLACEHOLDER_RE = re.compile(r"\{\s*\$?([A-Za-z_][A-Za-z0-9_]*)\s*\}")
_FORMATS = {"ftl", "mf2"}


class L10nError(ValueError):
    """Malformed l10n.bundle/1 manifest or catalog."""


@dataclass(frozen=True)
class Bundle:
    app_key: str          # app_line or app_hash the overlay targets
    locale: str           # BCP 47 tag, e.g. "fr", "pt-BR", "zh-Hant-TW"
    format: str           # "ftl" (Fluent) or "mf2" (MessageFormat 2)
    messages: dict        # message id -> translated pattern


def validate_bundle(bundle):
    if not bundle.app_key:
        raise L10nError("bundle needs an app_line or app_hash key")
    if not _LOCALE_RE.match(bundle.locale or ""):
        raise L10nError(f"locale {bundle.locale!r} is not a BCP 47 tag")
    if bundle.format not in _FORMATS:
        raise L10nError(f"format {bundle.format!r} not in {sorted(_FORMATS)}")
    if not bundle.messages:
        raise L10nError("bundle carries no messages")
    for msg_id, pattern in bundle.messages.items():
        if not msg_id or not isinstance(pattern, str) or not pattern:
            raise L10nError(f"message {msg_id!r} has an empty pattern")
    return bundle


def placeholders(pattern):
    return frozenset(_PLACEHOLDER_RE.findall(pattern))


def check_placeholder_parity(source, bundle):
    """Every translated message must keep the source's placeholders.

    Messages absent from the bundle are fine (fallback covers them);
    messages unknown to the source are refused so overlays cannot
    smuggle new strings under a translation's authority.
    """
    validate_bundle(bundle)
    for msg_id, pattern in bundle.messages.items():
        if msg_id not in source:
            raise L10nError(f"message {msg_id!r} not in source catalog")
        want, got = placeholders(source[msg_id]), placeholders(pattern)
        if want != got:
            raise L10nError(
                f"message {msg_id!r} placeholders {sorted(got)} "
                f"!= source {sorted(want)}")
    return True


def locale_fallback_chain(locale):
    """BCP 47 truncation chain: zh-Hant-TW -> zh-Hant -> zh."""
    if not _LOCALE_RE.match(locale or ""):
        raise L10nError(f"locale {locale!r} is not a BCP 47 tag")
    parts = locale.split("-")
    return tuple("-".join(parts[:i]) for i in range(len(parts), 0, -1))


def resolve(source, bundles, locale):
    """Resolve each source message through reader-ordered overlays.

    Bundles are consulted in reader order, restricted to the locale
    fallback chain (most specific first within each bundle's own
    locale match); the source pattern is the final fallback.  Returns
    {msg_id: (pattern, origin)} where origin is the supplying
    bundle's locale or "source".
    """
    chain = locale_fallback_chain(locale)
    for bundle in bundles:
        check_placeholder_parity(source, bundle)
    out = {}
    for msg_id, pattern in source.items():
        out[msg_id] = (pattern, "source")
        for wanted in chain:
            hit = next((b for b in bundles
                        if b.locale == wanted and msg_id in b.messages),
                       None)
            if hit is not None:
                out[msg_id] = (hit.messages[msg_id], hit.locale)
                break
    return out


def _demo():
    source = {"greet": "Hello { $name }", "bye": "Bye"}
    fr = Bundle("app:demo", "fr", "ftl", {"greet": "Bonjour { $name }"})
    out = resolve(source, [fr], "fr-CA")
    assert out["greet"][1] == "fr" and out["bye"][1] == "source"
    print("l10n_bundle ok")


if __name__ == "__main__":
    _demo()
