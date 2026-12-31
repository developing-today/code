import primitives.Primitives
import widgets.AutoHints

## Public cross-app contract for `qotd` (Quote of the Day).
## Provides deterministic daily quote selection matching `qotd/core/App.roc`,
## canonical URIs, `@ref(...)` transclusion directives, and `AutoHints` hints.
QotdApi := {}.{
    QuoteRef := {
        date_seed : Str,
        offset : U64,
        uri : Str,
    }.{}

    QuoteEntry := {
        date_seed : Str,
        author : Str,
        text : Str,
        uri : Str,
    }.{}

    ## Compute the deterministic daily quote index using `Primitives.hash_seed`.
    ## Returns 0 when `corpus_len == 0`.
    daily_index : Str, U64, U64 -> U64
    daily_index = |date_seed, offset, corpus_len| {
        if corpus_len == 0 {
            0
        } else {
            (Primitives.hash_seed(date_seed) + offset) % corpus_len
        }
    }

    ## Build the canonical URI for a daily quote ref (`id.qotd/v1:daily:<date_seed>`).
    to_uri : Str -> Str
    to_uri = |date_seed| Primitives.canonical_uri("qotd", "daily", date_seed)

    ## Build a typed `QuoteRef` for a given `date_seed` and offset.
    make_ref : Str, U64 -> QuoteRef
    make_ref = |date_seed, offset| {
        date_seed,
        offset,
        uri: to_uri(date_seed),
    }

    ## Emit a live `@ref(...)` transclusion directive for the daily quote.
    to_transclude_ref : Str -> Str
    to_transclude_ref = |date_seed| {
        "@ref(target=\"id.qotd/v1:daily:quote\", date=\"${Primitives.trim_ascii(date_seed)}\")"
    }

    ## Build an `AutoHints.Hint` item for a quote entry.
    to_hint : QuoteEntry, AutoHints.Source -> AutoHints.Hint
    to_hint = |entry, source| {
        ref: "qotd:${entry.date_seed}",
        label: entry.author,
        source,
        detail: entry.text,
    }
}

# --- Unit tests ---

expect {
    idx1 = QotdApi.daily_index("2026-12-31", 0, 100)
    idx2 = QotdApi.daily_index("2026-12-31", 0, 100)
    idx_empty = QotdApi.daily_index("2026-12-31", 3, 0)
    idx1 == idx2 and idx1 < 100 and idx_empty == 0
}

expect {
    ref = QotdApi.make_ref("2026-12-31", 0)
    ref.uri == "id.qotd/v1:daily:2026-12-31"
        and QotdApi.to_transclude_ref("2026-12-31") == "@ref(target=\"id.qotd/v1:daily:quote\", date=\"2026-12-31\")"
}

expect {
    entry = {
        date_seed: "2026-12-31",
        author: "Ada Lovelace",
        text: "Imagination is the Discovering Faculty.",
        uri: QotdApi.to_uri("2026-12-31"),
    }
    hint = QotdApi.to_hint(entry, AutoHints.Source.Cache)
    hint.ref == "qotd:2026-12-31"
        and hint.label == "Ada Lovelace"
        and (match hint.source { AutoHints.Source.Cache => Bool.True, _ => Bool.False })
}
