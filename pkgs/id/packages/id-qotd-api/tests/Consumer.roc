import qotd_api.QotdApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    idx1 = QotdApi.daily_index("2026-12-31", 0, 50)
    idx2 = QotdApi.daily_index("2026-12-31", 0, 50)
    idx_off = QotdApi.daily_index("2026-12-31", 1, 50)
    idx_zero = QotdApi.daily_index("2026-12-31", 2, 0)
    idx1 == idx2 and idx1 < 50 and idx_off == (idx1 + 1) % 50 and idx_zero == 0
}

expect {
    ref = QotdApi.make_ref("2026-12-31", 3)
    QotdApi.to_uri("2026-12-31") == "id.qotd/v1:daily:2026-12-31"
        and ref.date_seed == "2026-12-31"
        and ref.offset == 3
        and ref.uri == "id.qotd/v1:daily:2026-12-31"
        and QotdApi.to_transclude_ref(" 2026-12-31 ") == "@ref(target=\"id.qotd/v1:daily:quote\", date=\"2026-12-31\")"
}

expect {
    entry = {
        date_seed: "2026-12-31",
        author: "Grace Hopper",
        text: "A ship in port is safe.",
        uri: QotdApi.to_uri("2026-12-31"),
    }
    hint = QotdApi.to_hint(entry, AutoHints.Source.Cache)
    hint.ref == "qotd:2026-12-31"
        and hint.label == "Grace Hopper"
        and hint.detail == "A ship in port is safe."
}

expect {
    q = QotdApi.quote_for_date("2026-12-31")
    rec = QotdApi.to_graph_record(q)
    QotdApi.parse_quote_ref(q.uri) == Ok("2026-12-31")
        and QotdApi.parse_quote_ref("qotd:2026-12-31") == Ok("2026-12-31")
        and QotdApi.parse_quote_ref("invalid") == Err(InvalidQuoteRef)
        and List.len(QotdApi.default_quotes) == 10
        and QotdApi.quote_for_date_from([], "2026-12-31", 0).author == q.author
        and Str.contains(rec, "id.qotd/v1:daily:2026-12-31\ttype\t\"daily\"")
        and Str.contains(rec, "\tauthor\t")
        and Str.contains(rec, "\ttransclude\t")
}

