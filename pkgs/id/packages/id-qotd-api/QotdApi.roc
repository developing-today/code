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

    QuoteItem : {
        author : Str,
        text : Str,
    }

    ## Canonical curated 10-quote corpus shared with `pkgs/id/apps/qotd`.
    default_quotes : List(QuoteItem)
    default_quotes = [
        { author: "Edsger W. Dijkstra", text: "Simplicity is prerequisite for reliability." },
        { author: "Ken Thompson", text: "When in doubt, use brute force." },
        { author: "Brian Kernighan", text: "Debugging is twice as hard as writing the code in the first place." },
        { author: "Donald Knuth", text: "Premature optimization is the root of all evil." },
        { author: "C. A. R. Hoare", text: "Make it so simple that there are obviously no deficiencies." },
        { author: "Alan Perlis", text: "Simplicity does not precede complexity, but follows it." },
        { author: "Rob Pike", text: "Data dominates; choose the right data structures and algorithms follow." },
        { author: "Butler Lampson", text: "All problems in computer science can be solved by another level of indirection." },
        { author: "Fred Brooks", text: "Adding manpower to a late software project makes it later." },
        { author: "Barbara Liskov", text: "Modular design is the key to building systems that endure." },
    ]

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

    ## Parse a quote ref from canonical URI (`id.qotd/v1:daily:<date>`) or shorthand (`qotd:<date>`).
    parse_quote_ref : Str -> Try(Str, [InvalidQuoteRef])
    parse_quote_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "qotd:") {
            date_part = Primitives.trim_ascii(Str.drop_prefix(trimmed, "qotd:"))
            if date_part == "" { Err(InvalidQuoteRef) } else { Ok(date_part) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(parsed) if parsed.app_id == "qotd" and parsed.kind == "daily" => Ok(parsed.id)
                _ => Err(InvalidQuoteRef)
            }
        }
    }

    ## Build a typed `QuoteRef` for a given `date_seed` and offset.
    make_ref : Str, U64 -> QuoteRef
    make_ref = |date_seed, offset| {
        date_seed,
        offset,
        uri: to_uri(date_seed),
    }

    ## Deterministically resolve a `QuoteEntry` for `date_seed` from `corpus`
    ## (falling back to `default_quotes` when `corpus` is empty).
    quote_for_date_from : List(QuoteItem), Str, U64 -> QuoteEntry
    quote_for_date_from = |corpus, date_seed, offset| {
        clean_date = Primitives.trim_ascii(date_seed)
        effective = if List.is_empty(corpus) { default_quotes } else { corpus }
        idx = daily_index(clean_date, offset, List.len(effective))
        picked = match List.get(effective, idx) {
            Ok(item) => item
            Err(_) => { author: "Edsger W. Dijkstra", text: "Simplicity is prerequisite for reliability." }
        }
        {
            date_seed: clean_date,
            author: picked.author,
            text: picked.text,
            uri: to_uri(clean_date),
        }
    }

    ## Deterministically resolve the built-in daily `QuoteEntry` for `date_seed`.
    quote_for_date : Str -> QuoteEntry
    quote_for_date = |date_seed| quote_for_date_from(default_quotes, date_seed, 0)

    ## Emit a live `@ref(...)` transclusion directive for the daily quote.
    to_transclude_ref : Str -> Str
    to_transclude_ref = |date_seed| {
        "@ref(target=\"id.qotd/v1:daily:quote\", date=\"${Primitives.trim_ascii(date_seed)}\")"
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for a daily quote entry.
    to_graph_record : QuoteEntry -> Str
    to_graph_record = |entry| {
        subject = if Primitives.trim_ascii(entry.uri) == "" { to_uri(entry.date_seed) } else { Primitives.trim_ascii(entry.uri) }
        lines = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote("daily")),
            Primitives.graph_triple(subject, "author", Primitives.json_quote(entry.author)),
            Primitives.graph_triple(subject, "text", Primitives.json_quote(entry.text)),
            Primitives.graph_triple(subject, "transclude", Primitives.json_quote(to_transclude_ref(entry.date_seed))),
        ]
        Str.join_with(lines, "\n")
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
        and QotdApi.parse_quote_ref("id.qotd/v1:daily:2026-12-31") == Ok("2026-12-31")
        and QotdApi.parse_quote_ref("qotd:2027-01-01") == Ok("2027-01-01")
        and QotdApi.parse_quote_ref("qotd: ") == Err(InvalidQuoteRef)
        and QotdApi.parse_quote_ref("id.vault/v1:note:a") == Err(InvalidQuoteRef)
}

expect {
    q1 = QotdApi.quote_for_date("2026-12-31")
    q2 = QotdApi.quote_for_date("2026-12-31")
    q_custom = QotdApi.quote_for_date_from([{ author: "Ada", text: "Notes" }], "2026-12-31", 0)
    q_fallback = QotdApi.quote_for_date_from([], "2026-12-31", 0)
    rec = QotdApi.to_graph_record(q1)
    q1.uri == "id.qotd/v1:daily:2026-12-31"
        and q1.author == q2.author
        and q1.text == q2.text
        and q1.author != ""
        and q1.text != ""
        and q_custom.author == "Ada"
        and q_fallback.author == q1.author
        and Str.contains(rec, "id.qotd/v1:daily:2026-12-31\ttype\t\"daily\"")
        and Str.contains(rec, "\tauthor\t")
        and Str.contains(rec, "\ttransclude\t\"@ref(")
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
