# Strictly additive AsciiWords and EditSpan boundary/UTF-16 invariant tests (Refs #5199).
import text.AsciiWords
import text.EditSpan

TextToolsBoundary1533z := {}.{}

expect {
    # All seven AsciiWords.Style conversions stay mutually consistent on acronym-heavy identifiers.
    src = "XMLHttp2RequestID"
    len = Str.count_utf8_bytes(src)
    AsciiWords.split(src, len) == Ok(["xml", "http2", "request", "id"])
        and AsciiWords.convert(src, len, AsciiWords.Style.Snake) == Ok("xml_http2_request_id")
        and AsciiWords.convert(src, len, AsciiWords.Style.Dot) == Ok("xml.http2.request.id")
        and AsciiWords.convert(src, len, AsciiWords.Style.Camel) == Ok("xmlHttp2RequestId")
        and AsciiWords.convert(src, len, AsciiWords.Style.Pascal) == Ok("XmlHttp2RequestId")
        and AsciiWords.convert(src, len, AsciiWords.Style.Title) == Ok("Xml Http2 Request Id")
        and AsciiWords.convert(src, len, AsciiWords.Style.Constant) == Ok("XML_HTTP2_REQUEST_ID")
        and AsciiWords.convert(src, len, AsciiWords.Style.Kebab) == AsciiWords.slug(src, len)
}

expect {
    # slug_preview never exceeds max_bytes and monotonically reduces omitted_words as budget grows.
    src = "cloud scale latency budget"
    match (
        AsciiWords.slug_preview(src, 64, 5),
        AsciiWords.slug_preview(src, 64, 11),
        AsciiWords.slug_preview(src, 64, 19),
        AsciiWords.slug_preview(src, 64, 64),
    ) {
        (Ok(p1), Ok(p2), Ok(p3), Ok(p4)) =>
            p1.slug == "cloud" and p1.omitted_words == 3
                and p2.slug == "cloud-scale" and p2.omitted_words == 2
                and p3.slug == "cloud-scale-latency" and p3.omitted_words == 1
                and p4.slug == "cloud-scale-latency-budget" and p4.omitted_words == 0
        _ => Bool.False
    }
}

expect {
    # EditSpan.between + replace_range round-trips across multi-byte UTF-8 and emoji edits.
    pairs = [
        ("hello world", "hello roc world"),
        ("café", "cafe"),
        ("🚀✨", "🚀🔥✨"),
        ("prefix-中-suffix", "prefix-日-suffix"),
        ("", "🌱"),
        ("🌱", ""),
    ]
    List.all(pairs, |(before, after)| match EditSpan.between(before, after) {
        Err(_) => Bool.False
        Ok(span) => {
            new_bytes = Str.to_utf8(after)
            inserted = List.take_first(List.drop_first(new_bytes, span.start), span.new_end - span.start)
            match EditSpan.replace_range(before, span.start, span.old_end, Str.from_utf8_lossy(inserted)) {
                Ok(reconstructed) => reconstructed == after
                Err(_) => Bool.False
            }
        }
    })
}

expect {
    # UTF-16 range conversion aligns with slice_exact and rejects mid-surrogate splits.
    sample = "id:🙂€!"
    match (
        EditSpan.utf16_range_to_bytes(sample, 3, 5),
        EditSpan.utf16_range_to_bytes(sample, 5, 6),
        EditSpan.utf16_range_to_bytes(sample, 3, 4),
        EditSpan.utf16_range_to_bytes(sample, 4, 5),
    ) {
        (
            Ok(emoji),
            Ok(euro),
            Err(EditSpan.ReplaceFailure.SplitScalar),
            Err(EditSpan.ReplaceFailure.SplitScalar),
        ) =>
            match (EditSpan.slice_exact(sample, emoji.start, emoji.stop), EditSpan.slice_exact(sample, euro.start, euro.stop)) {
                (Ok(face), Ok(currency)) => face == "🙂" and currency == "€"
                _ => Bool.False
            }
        _ => Bool.False
    }
}
