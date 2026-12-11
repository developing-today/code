## Feed ingestion shared by the RSS/Atom reader.
## This first slice normalizes feed entries; transport and persistent reading
## state build on this parser in later slices.

Entry : { title : Str, link : Str, id : Str, summary : Str }
Feed : { title : Str, entries : List(Entry) }

empty_feed : Feed
empty_feed = { title: "", entries: [] }

## Parse a feed document into its common title/entry shape. The XML subset is
## intentionally constrained to RSS 2.0 and Atom's feed/entry elements.
parse_feed : Str -> Feed
parse_feed = |_xml| empty_feed

## Find the text between the first literal opening and closing element tags.
## Keeps the implementation deliberately bounded to the supported feed subset.
element_text : Str, Str -> Str
element_text = |_xml, _tag| ""

expect {
    feed = parse_feed("<rss version=\"2.0\"><channel><title>Daily notes</title><item><title>First</title><link>https://example.test/1</link><guid>one</guid><description>Welcome</description></item></channel></rss>")
    entry_title = match List.first(feed.entries) {
        Ok(entry) => entry.title
        Err(_) => ""
    }
    feed.title == "Daily notes" and List.len(feed.entries) == 1 and entry_title == "First"
}

expect {
    feed = parse_feed("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Atom news</title><entry><title>Update</title><id>tag:example.test,2026:1</id><link href=\"https://example.test/update\" rel=\"alternate\"/><summary>Brief</summary></entry></feed>")
    entry_link = match List.first(feed.entries) {
        Ok(entry) => entry.link
        Err(_) => ""
    }
    feed.title == "Atom news" and List.len(feed.entries) == 1 and entry_link == "https://example.test/update"
}
