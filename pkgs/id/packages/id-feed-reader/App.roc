## Feed ingestion shared by the RSS/Atom reader.
## This first slice normalizes feed entries; transport and persistent reading
## state build on this parser in later slices.

Entry : { title : Str, link : Str, id : Str, summary : Str }
Feed : { title : Str, entries : List(Entry) }

empty_feed : Feed
empty_feed = { title: "", entries: [] }

## Parse the commonly used RSS 2.0 and Atom feed shape into a shared model.
## It is intentionally a small feed subset, not a general-purpose XML parser.
App := {}.{
    parse_feed : Str -> Feed
    parse_feed = |xml| parse_feed_impl(xml)
}

parse_feed_impl : Str -> Feed
parse_feed_impl = |xml| {
    is_atom = Str.contains(xml, "<feed")
    is_rss = Str.contains(xml, "<rss")
    kind = if is_atom { "entry" } else { "item" }
    if is_atom or is_rss {
        # Feed metadata in the supported subset comes before the first
        # literal entry. An entry title is not a fallback for the feed.
        bytes = Str.to_utf8(xml)
        first_entry = find_bytes(bytes, Str.to_utf8("<${kind}>"), 0)
        header = slice(xml, 0, first_entry)
        { title: element_text(header, "title"), entries: collect_entries(xml, kind, []) }
    } else {
        empty_feed
    }
}

collect_entries : Str, Str, List(Entry) -> List(Entry)
collect_entries = |xml, kind, acc| {
    if List.len(acc) >= 100 {
        acc
    } else {
        bytes = Str.to_utf8(xml)
        open = Str.to_utf8("<${kind}>")
        close = Str.to_utf8("</${kind}>")
        start = find_bytes(bytes, open, 0)
        if start >= List.len(bytes) {
            acc
        } else {
            body_start = start + List.len(open)
            end = find_bytes(bytes, close, body_start)
            if end >= List.len(bytes) {
                acc
            } else {
                body = slice(xml, body_start, end - body_start)
                rest_start = end + List.len(close)
                rest = slice(xml, rest_start, List.len(bytes) - rest_start)
                collect_entries(rest, kind, List.append(acc, parse_entry(body, kind == "entry")))
            }
        }
    }
}

parse_entry : Str, Bool -> Entry
parse_entry = |xml, is_atom| {
    title = element_text(xml, "title")
    summary = if is_atom { element_text(xml, "summary") } else { element_text(xml, "description") }
    link = if is_atom { atom_link(xml) } else { element_text(xml, "link") }
    id = if is_atom { element_text(xml, "id") } else { element_text(xml, "guid") }
    { title, link, id, summary }
}

## Atom links carry the URL in an href attribute. This minimal reader
## selects the first href without distinguishing link relations.
atom_link : Str -> Str
atom_link = |xml| {
    bytes = Str.to_utf8(xml)
    marker = Str.to_utf8("href=\"")
    start = find_bytes(bytes, marker, 0)
    if start >= List.len(bytes) {
        ""
    } else {
        value_start = start + List.len(marker)
        end = find_byte(bytes, 34, value_start)
        if end >= List.len(bytes) { "" } else { slice(xml, value_start, end - value_start) }
    }
}

## Find the first element text. The opening and closing tags must be literal
## unprefixed XML tags, as in RSS 2.0 and the common Atom representation.
element_text : Str, Str -> Str
element_text = |xml, tag| {
    bytes = Str.to_utf8(xml)
    open = Str.to_utf8("<${tag}>")
    close = Str.to_utf8("</${tag}>")
    start = find_bytes(bytes, open, 0)
    if start >= List.len(bytes) {
        ""
    } else {
        value_start = start + List.len(open)
        end = find_bytes(bytes, close, value_start)
        if end >= List.len(bytes) { "" } else { slice(xml, value_start, end - value_start) }
    }
}

find_bytes : List(U8), List(U8), U64 -> U64
find_bytes = |hay, needle, at| {
    if at + List.len(needle) > List.len(hay) {
        List.len(hay)
    } else if bytes_match(hay, needle, at, 0) {
        at
    } else {
        find_bytes(hay, needle, at + 1)
    }
}

bytes_match : List(U8), List(U8), U64, U64 -> Bool
bytes_match = |hay, needle, at, offset| {
    if offset >= List.len(needle) {
        Bool.True
    } else if (List.get(hay, at + offset) ?? 0) == (List.get(needle, offset) ?? 1) {
        bytes_match(hay, needle, at, offset + 1)
    } else {
        Bool.False
    }
}

find_byte : List(U8), U8, U64 -> U64
find_byte = |bytes, target, at| {
    if at >= List.len(bytes) {
        List.len(bytes)
    } else if (List.get(bytes, at) ?? 0) == target {
        at
    } else {
        find_byte(bytes, target, at + 1)
    }
}

slice : Str, U64, U64 -> Str
slice = |text, start, len| Str.from_utf8_lossy(List.sublist(Str.to_utf8(text), { start, len }))

expect {
    feed = App.parse_feed("<rss version=\"2.0\"><channel><title>Daily notes</title><item><title>First</title><link>https://example.test/1</link><guid>one</guid><description>Welcome</description></item></channel></rss>")
    entry_title = match List.first(feed.entries) {
        Ok(entry) => entry.title
        Err(_) => ""
    }
    feed.title == "Daily notes" and List.len(feed.entries) == 1 and entry_title == "First"
}

expect {
    feed = App.parse_feed("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Atom news</title><entry><title>Update</title><id>tag:example.test,2026:1</id><link href=\"https://example.test/update\" rel=\"alternate\"/><summary>Brief</summary></entry></feed>")
    entry_link = match List.first(feed.entries) {
        Ok(entry) => entry.link
        Err(_) => ""
    }
    feed.title == "Atom news" and List.len(feed.entries) == 1 and entry_link == "https://example.test/update"
}

## The parser never reads an item-shaped tag outside the feed's entry type and
## caps pathological feeds at 100 entries.
expect List.is_empty(App.parse_feed("<root><item><title>Not a feed</title></item></root>").entries)
