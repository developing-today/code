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
    parse_feed = |xml| parse_feed_impl(without_ignored_markup(xml))

    ## Limit the full source before cleaning or parsing it. Bytes in
    ## comments, trailers and multibyte UTF-8 text count toward the cap.
    parse_feed_with_limit : Str, U64 -> Try(Feed, [TooManySourceBytes])
    parse_feed_with_limit = |xml, max_bytes| {
        if Str.count_utf8_bytes(xml) > max_bytes { Err(TooManySourceBytes) }
        else { Ok(parse_feed(xml)) }
    }

}

# Ignore comments and processing instructions before scanning tags.
# Delimiters inside CDATA are literal text; preserve them verbatim.
without_ignored_markup : Str -> Str
without_ignored_markup = |xml| {
    if Str.contains(xml, "<!--") or Str.contains(xml, "<?") {
        Str.from_utf8_lossy(keep_xml(Str.to_utf8(xml), 0, 0, []))
    } else {
        xml
    }
}

keep_xml : List(U8), U64, U64, List(U8) -> List(U8)
keep_xml = |bytes, kept_from, cursor, result| {
    size = List.len(bytes)
    at = find_byte(bytes, 60, cursor)
    if at >= size {
        List.concat(result, List.sublist(bytes, { start: kept_from, len: size - kept_from }))
    } else if bytes_match(bytes, Str.to_utf8("<!--"), at, 0) {
        kept = List.concat(result, List.sublist(bytes, { start: kept_from, len: at - kept_from }))
        closed = find_bytes(bytes, Str.to_utf8("-->"), at + 4)
        if closed >= size { kept }
        else { keep_xml(bytes, closed + 3, closed + 3, kept) }
    } else if bytes_match(bytes, Str.to_utf8("<?"), at, 0) {
        kept = List.concat(result, List.sublist(bytes, { start: kept_from, len: at - kept_from }))
        closed = find_bytes(bytes, Str.to_utf8("?>"), at + 2)
        if closed >= size { kept }
        else { keep_xml(bytes, closed + 2, closed + 2, kept) }
    } else if bytes_match(bytes, Str.to_utf8("<![CDATA["), at, 0) {
        closed = find_bytes(bytes, Str.to_utf8("]]>"), at + 9)
        if closed >= size {
            List.concat(result, List.sublist(bytes, { start: kept_from, len: size - kept_from }))
        } else {
            keep_xml(bytes, kept_from, closed + 3, result)
        }
    } else {
        keep_xml(bytes, kept_from, at + 1, result)
    }
}

# This reader accepts an optional UTF-8 BOM and XML declaration. The
# first element, not a nested tag or a longer name, chooses the format.
document_root : List(U8) -> U64
document_root = |bytes| {
    bom = [239, 187, 191]
    start = if bytes_match(bytes, bom, 0, 0) { 3 } else { 0 }
    first = skip_xml_space(bytes, start)
    if bytes_match(bytes, Str.to_utf8("<?xml"), first, 0) and xml_space(List.get(bytes, first + 5) ?? 0) {
        end = find_bytes(bytes, Str.to_utf8("?>"), first + 5)
        if end >= List.len(bytes) { end } else { skip_xml_space(bytes, end + 2) }
    } else {
        first
    }
}

root_matches : List(U8), U64, Str -> Bool
root_matches = |bytes, root, tag| {
    prefix = Str.to_utf8("<${tag}")
    if bytes_match(bytes, prefix, root, 0) {
        match find_element_open(bytes, prefix, root) {
            Ok(element) => element.start == root
            Err(NoEntry) => Bool.False
        }
    } else {
        Bool.False
    }
}

parse_feed_impl : Str -> Feed
parse_feed_impl = |xml| {
    source = Str.to_utf8(xml)
    root = document_root(source)
    is_atom = root_matches(source, root, "feed")
    is_rss = root_matches(source, root, "rss")
    if is_atom or is_rss {
        # Do not read a second document or trailer as part of this feed.
        # At EOF, keep the historical recovery of fully closed entries.
        root_close = if is_atom { "</feed>" } else { "</rss>" }
        end = find_markup_bytes(source, Str.to_utf8(root_close), root)
        bytes = List.take_first(source, end)
        if is_rss {
            match find_element_open(bytes, Str.to_utf8("<channel"), root) {
                Err(NoEntry) => empty_feed
                Ok(channel) => {
                    channel_end = find_markup_bytes(bytes, Str.to_utf8("</channel>"), channel.body)
                    channel_bytes = List.sublist(bytes, { start: channel.body, len: channel_end - channel.body })
                    parse_content(channel_bytes, Bool.False)
                }
            }
        } else {
            parse_content(bytes, Bool.True)
        }
    } else {
        empty_feed
    }
}

parse_content : List(U8), Bool -> Feed
parse_content = |bytes, is_atom| {
    kind = if is_atom { "entry" } else { "item" }
    # An entry title is not a fallback for the feed.
    open = Str.to_utf8("<${kind}")
    close = Str.to_utf8("</${kind}>")
    first_entry = match find_element_open(bytes, open, 0) {
        Err(NoEntry) => List.len(bytes)
        Ok(entry) => entry.start
    }
    header = Str.from_utf8_lossy(List.take_first(bytes, first_entry))
    # Optional RSS image and text-input metadata each have their own title.
    feed_header = if is_atom { header } else {
        without_metadata_element(without_metadata_element(header, "image"), "textInput")
    }
    { title: element_text(feed_header, "title"), entries: collect_entries(bytes, first_entry, open, close, is_atom, []) }
}

ElementOpen : { start : U64, body : U64 }

# Recognize a complete unprefixed start tag, with optional quoted attributes.
# A self-closing element must not consume a later element's closing tag.
find_element_open : List(U8), List(U8), U64 -> Try(ElementOpen, [NoEntry])
find_element_open = |bytes, prefix, cursor| {
    start = find_markup_bytes(bytes, prefix, cursor)
    if start >= List.len(bytes) {
        Err(NoEntry)
    } else {
        boundary = start + List.len(prefix)
        byte = List.get(bytes, boundary) ?? 0
        if byte == 62 {
            Ok({ start, body: boundary + 1 })
        } else if xml_space(byte) or byte == 47 {
            match parse_atom_attributes(bytes, boundary, { href: "", relation: "alternate" }) {
                Err(_) => find_element_open(bytes, prefix, boundary)
                Ok(tag) =>
                    if (List.get(bytes, tag.next - 2) ?? 0) == 47 {
                        find_element_open(bytes, prefix, tag.next)
                    } else {
                        Ok({ start, body: tag.next })
                    }
            }
        } else {
            find_element_open(bytes, prefix, boundary)
        }
    }
}

# Keep one backing byte list. Advancing a cursor avoids copying the
# unparsed tail (potentially most of the feed) after each bounded entry.
collect_entries : List(U8), U64, List(U8), List(U8), Bool, List(Entry) -> List(Entry)
collect_entries = |bytes, cursor, open, close, is_atom, acc| {
    if List.len(acc) >= 100 {
        acc
    } else {
        match find_element_open(bytes, open, cursor) {
            Err(NoEntry) => acc
            Ok(entry) => {
                end = find_markup_bytes(bytes, close, entry.body)
                if end >= List.len(bytes) {
                    acc
                } else {
                    body = Str.from_utf8_lossy(List.sublist(bytes, { start: entry.body, len: end - entry.body }))
                    collect_entries(bytes, end + List.len(close), open, close, is_atom, List.append(acc, parse_entry(body, is_atom)))
                }
            }
        }
    }
}

# Atom permits one optional source block carrying metadata about a
# different feed. Its title, ID and links do not describe this entry.
# Skip that block but leave the original text elsewhere untouched.
without_metadata_element : Str, Str -> Str
without_metadata_element = |xml, tag| {
    bytes = Str.to_utf8(xml)
    match find_element_open(bytes, Str.to_utf8("<${tag}"), 0) {
        Err(NoEntry) => xml
        Ok(source) => {
            close = Str.to_utf8("</${tag}>")
            end = find_markup_bytes(bytes, close, source.body)
            prefix = List.take_first(bytes, source.start)
            if end >= List.len(bytes) {
                Str.from_utf8_lossy(prefix)
            } else {
                Str.from_utf8_lossy(List.concat(prefix, List.drop_first(bytes, end + List.len(close))))
            }
        }
    }
}

parse_entry : Str, Bool -> Entry
parse_entry = |xml, is_atom| {
    own = if is_atom { without_metadata_element(xml, "source") } else { xml }
    title = element_text(own, "title")
    summary = if is_atom { element_text(own, "summary") } else { element_text(own, "description") }
    raw_link = if is_atom { atom_link(own) } else { element_text(own, "link") }
    link = Str.join_with(Str.split_on(raw_link, "&amp;"), "&")
    id = if is_atom { element_text(own, "id") } else { element_text(own, "guid") }
    { title, link, id, summary }
}

## In this literal-tag subset, only an Atom link element can supply the
## entry URL. A missing rel is alternate; unrelated relations are skipped.
AtomAttributes : { href : Str, relation : Str }

atom_link : Str -> Str
atom_link = |xml| search_atom_links(Str.to_utf8(xml), 0)

search_atom_links : List(U8), U64 -> Str
search_atom_links = |bytes, cursor| {
    start = find_markup_bytes(bytes, Str.to_utf8("<link"), cursor)
    boundary = start + 5
    if start >= List.len(bytes) {
        ""
    } else if !xml_space(List.get(bytes, boundary) ?? 0) {
        search_atom_links(bytes, boundary)
    } else {
        match parse_atom_attributes(bytes, boundary, { href: "", relation: "alternate" }) {
            Ok(link) =>
                if link.attrs.relation == "alternate" and link.attrs.href != "" { link.attrs.href }
                else { search_atom_links(bytes, link.next) }
            Err(_) => search_atom_links(bytes, boundary)
        }
    }
}

xml_space : U8 -> Bool
xml_space = |b| b == 32 or b == 9 or b == 10 or b == 13

skip_xml_space : List(U8), U64 -> U64
skip_xml_space = |bytes, cursor| {
    if xml_space(List.get(bytes, cursor) ?? 0) { skip_xml_space(bytes, cursor + 1) }
    else { cursor }
}

atom_attr_end : List(U8), U64 -> U64
atom_attr_end = |bytes, cursor| match List.get(bytes, cursor) {
    Err(_) => cursor
    Ok(b) =>
        if xml_space(b) or b == 61 or b == 47 or b == 62 or b == 60 or b == 34 or b == 39 { cursor }
        else { atom_attr_end(bytes, cursor + 1) }
}

parse_atom_attributes : List(U8), U64, AtomAttributes -> Try({ attrs : AtomAttributes, next : U64 }, [MalformedTag])
parse_atom_attributes = |bytes, cursor, attrs| {
    at = skip_xml_space(bytes, cursor)
    b = List.get(bytes, at) ?? 0
    if b == 62 {
        Ok({ attrs, next: at + 1 })
    } else if b == 47 and (List.get(bytes, at + 1) ?? 0) == 62 {
        Ok({ attrs, next: at + 2 })
    } else {
        name_end = atom_attr_end(bytes, at)
        equals_at = skip_xml_space(bytes, name_end)
        quote_at = skip_xml_space(bytes, equals_at + 1)
        quote = List.get(bytes, quote_at) ?? 0
        if name_end == at or (List.get(bytes, equals_at) ?? 0) != 61 or (quote != 34 and quote != 39) {
            Err(MalformedTag)
        } else {
            content_start = quote_at + 1
            content_end = find_byte(bytes, quote, content_start)
            after = List.get(bytes, content_end + 1) ?? 0
            if content_end >= List.len(bytes) or (!xml_space(after) and after != 47 and after != 62) {
                Err(MalformedTag)
            } else {
                name = Str.from_utf8_lossy(List.sublist(bytes, { start: at, len: name_end - at }))
                value = Str.from_utf8_lossy(List.sublist(bytes, { start: content_start, len: content_end - content_start }))
                updated = if name == "href" { { href: value, relation: attrs.relation } }
                    else if name == "rel" { { href: attrs.href, relation: value } }
                    else { attrs }
                parse_atom_attributes(bytes, content_end + 1, updated)
            }
        }
    }
}

## Find the first element text in a closed unprefixed field. Ordinary
## Atom text types and XML language attributes don't change its contents.
element_text : Str, Str -> Str
element_text = |xml, tag| {
    bytes = Str.to_utf8(xml)
    open = Str.to_utf8("<${tag}")
    close = Str.to_utf8("</${tag}>")
    match find_element_open(bytes, open, 0) {
        Err(NoEntry) => ""
        Ok(field) => {
            end = find_markup_bytes(bytes, close, field.body)
            if end >= List.len(bytes) { "" } else { slice(xml, field.body, end - field.body) }
        }
    }
}

# Ordinary tag searches ignore literal markup inside a CDATA section.
# Retain original byte offsets so text extraction remains unchanged.
find_markup_bytes : List(U8), List(U8), U64 -> U64
find_markup_bytes = |hay, needle, at| {
    size = List.len(hay)
    if at + List.len(needle) > size {
        size
    } else if (List.get(hay, at) ?? 0) != 60 {
        find_markup_bytes(hay, needle, at + 1)
    } else if bytes_match(hay, Str.to_utf8("<![CDATA["), at, 0) {
        closed = find_bytes(hay, Str.to_utf8("]]>"), at + 9)
        if closed >= size { size } else { find_markup_bytes(hay, needle, closed + 3) }
    } else if bytes_match(hay, needle, at, 0) {
        at
    } else {
        find_markup_bytes(hay, needle, at + 1)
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
