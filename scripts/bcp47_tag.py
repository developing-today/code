#!/usr/bin/env python3
"""BCP 47 language-tag parsing and canonicalization (RFC 5646, #27221).

Two parser modes, made explicit:
- "well-formed": structural validity per the RFC 5646 ABNF only.
- "valid": well-formed AND every subtag present in a (here, deliberately
  small built-in) IANA Language Subtag Registry subset; unknown subtags
  are refused rather than silently accepted.

Canonical case (RFC 5646 section 2.1.1): language lowercase, script
titlecase, region uppercase, variants/extensions/private-use lowercase.
Grandfathered tags canonicalize to their Preferred-Value where one exists.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass

# Grandfathered tags with a Preferred-Value (RFC 5646 section 2.2.8).
GRANDFATHERED_PREFERRED = {
    "i-klingon": "tlh",
    "i-pwn": "pwn",
    "i-tao": "tao",
    "i-tay": "tay",
    "i-tsu": "tsu",
    "art-lojban": "jbo",
    "cel-gaulish": "xtg",
    "no-bok": "nb",
    "no-nyn": "nn",
    "zh-guoyu": "cmn",
    "zh-hakka": "hak",
    "zh-min-nan": "nan",
    "zh-xiang": "hsn",
}
GRANDFATHERED_IRREGULAR = {
    "en-gb-oed",
    "i-ami",
    "i-bnn",
    "i-default",
    "i-enochian",
    "i-hak",
    "i-lux",
    "i-mingo",
    "i-navajo",
    "i-klingon",
    "sgn-be-fr",
    "sgn-be-nl",
    "sgn-ch-de",
}

# Deliberately small registry subset for "valid" mode; extend as needed.
KNOWN_LANGUAGES = {
    "en",
    "de",
    "fr",
    "es",
    "pt",
    "zh",
    "ja",
    "ko",
    "ar",
    "hi",
    "ru",
    "it",
    "nl",
    "sv",
    "nb",
    "nn",
    "tlh",
    "cmn",
    "nan",
    "hak",
    "hsn",
    "jbo",
    "xtg",
    "pwn",
    "tao",
    "tay",
    "tsu",
}
KNOWN_SCRIPTS = {
    "Latn",
    "Cyrl",
    "Arab",
    "Hans",
    "Hant",
    "Deva",
    "Hebr",
    "Grek",
    "Jpan",
    "Kore",
}
KNOWN_REGIONS = {
    "US",
    "GB",
    "DE",
    "FR",
    "ES",
    "PT",
    "CN",
    "TW",
    "JP",
    "KR",
    "BR",
    "CA",
    "AU",
    "IN",
    "RU",
    "IT",
    "NL",
    "SE",
    "NO",
    "419",
}
KNOWN_VARIANTS = {
    "1901",
    "1996",
    "rozaj",
    "biske",
    "valencia",
    "pinyin",
    "wadegile",
    "oxendict",
}

_ALPHA = re.compile(r"^[A-Za-z]+$")
_ALNUM = re.compile(r"^[A-Za-z0-9]+$")


@dataclass(frozen=True)
class LanguageTag:
    language: str
    extlang: tuple[str, ...] = ()
    script: str | None = None
    region: str | None = None
    variants: tuple[str, ...] = ()
    extensions: tuple[tuple[str, tuple[str, ...]], ...] = ()
    private_use: tuple[str, ...] = ()

    def canonical(self) -> str:
        parts = [] if self.language == "x" else [self.language.lower()]
        parts.extend(e.lower() for e in self.extlang)
        if self.script:
            parts.append(self.script.title())
        if self.region:
            parts.append(self.region.upper())
        parts.extend(v.lower() for v in self.variants)
        for singleton, subtags in self.extensions:
            parts.append(singleton.lower())
            parts.extend(s.lower() for s in subtags)
        if self.private_use:
            parts.append("x")
            parts.extend(s.lower() for s in self.private_use)
        return "-".join(parts)


def parse(tag: str, *, mode: str = "well-formed") -> LanguageTag:
    if mode not in ("well-formed", "valid"):
        raise ValueError(f"unknown parser mode {mode!r}")
    if not tag or len(tag) > 64:
        raise ValueError("empty or overlong language tag")
    lowered = tag.lower()
    if lowered in GRANDFATHERED_PREFERRED:
        return parse(GRANDFATHERED_PREFERRED[lowered], mode=mode)
    if lowered in GRANDFATHERED_IRREGULAR:
        raise ValueError(
            f"irregular grandfathered tag {tag!r} has no "
            "canonical form; refuse rather than guess"
        )
    subtags = tag.split("-")
    if any(not (1 <= len(s) <= 8) or not _ALNUM.match(s) for s in subtags):
        raise ValueError(f"malformed subtag in {tag!r}")
    if subtags[0].lower() == "x":
        if len(subtags) < 2:
            raise ValueError("private-use tag needs at least one subtag")
        return LanguageTag(
            language="x", private_use=tuple(s.lower() for s in subtags[1:])
        )
    language = subtags[0]
    if not (2 <= len(language) <= 8 and _ALPHA.match(language)):
        raise ValueError(f"malformed language subtag {language!r}")
    i = 1
    extlang: list[str] = []
    while (
        i < len(subtags)
        and len(extlang) < 3
        and len(subtags[i]) == 3
        and _ALPHA.match(subtags[i])
        and len(language) <= 3
    ):
        extlang.append(subtags[i].lower())
        i += 1
    script = None
    if i < len(subtags) and len(subtags[i]) == 4 and _ALPHA.match(subtags[i]):
        script = subtags[i].title()
        i += 1
    region = None
    if i < len(subtags) and (
        (len(subtags[i]) == 2 and _ALPHA.match(subtags[i]))
        or (len(subtags[i]) == 3 and subtags[i].isdigit())
    ):
        region = subtags[i].upper()
        i += 1
    variants: list[str] = []
    while i < len(subtags) and (
        (5 <= len(subtags[i]) <= 8)
        or (len(subtags[i]) == 4 and subtags[i][0].isdigit())
    ):
        if subtags[i].lower() in variants:
            raise ValueError(f"duplicate variant {subtags[i]!r}")
        variants.append(subtags[i].lower())
        i += 1
    extensions: list[tuple[str, tuple[str, ...]]] = []
    seen_singletons: set[str] = set()
    while i < len(subtags) and len(subtags[i]) == 1 and subtags[i].lower() != "x":
        singleton = subtags[i].lower()
        if singleton in seen_singletons:
            raise ValueError(f"duplicate extension singleton {singleton!r}")
        seen_singletons.add(singleton)
        i += 1
        subs: list[str] = []
        while i < len(subtags) and 2 <= len(subtags[i]) <= 8:
            subs.append(subtags[i].lower())
            i += 1
        if not subs:
            raise ValueError(f"extension {singleton!r} has no subtags")
        extensions.append((singleton, tuple(subs)))
    private_use: tuple[str, ...] = ()
    if i < len(subtags) and subtags[i].lower() == "x":
        i += 1
        if i >= len(subtags):
            raise ValueError("private-use marker with no subtags")
        private_use = tuple(s.lower() for s in subtags[i:])
        i = len(subtags)
    if i != len(subtags):
        raise ValueError(f"unparsed trailing subtags in {tag!r}")
    result = LanguageTag(
        language.lower(),
        tuple(extlang),
        script,
        region,
        tuple(variants),
        tuple(extensions),
        private_use,
    )
    if mode == "valid":
        _validate_registry(result)
    return result


def _validate_registry(tag: LanguageTag) -> None:
    if tag.language != "x" and tag.language not in KNOWN_LANGUAGES:
        raise ValueError(f"language {tag.language!r} not in registry subset")
    if tag.script and tag.script not in KNOWN_SCRIPTS:
        raise ValueError(f"script {tag.script!r} not in registry subset")
    if tag.region and tag.region not in KNOWN_REGIONS:
        raise ValueError(f"region {tag.region!r} not in registry subset")
    for variant in tag.variants:
        if variant not in KNOWN_VARIANTS:
            raise ValueError(f"variant {variant!r} not in registry subset")


def canonicalize(tag: str, *, mode: str = "well-formed") -> str:
    return parse(tag, mode=mode).canonical()


def _self_check() -> None:
    assert canonicalize("EN-us") == "en-US"
    assert canonicalize("zh-HANT-tw") == "zh-Hant-TW"
    assert canonicalize("i-klingon") == "tlh"
    assert canonicalize("de-DE-1901", mode="valid") == "de-DE-1901"
    print("bcp47_tag self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
