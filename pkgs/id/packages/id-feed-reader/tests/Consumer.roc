import feed.App

Consumer := {}.{}

expect {
    result = App.parse_feed("<rss version=\"2.0\"><channel><title>Café</title><item><title>First</title><link>https://example.test/1</link><guid>a</guid><description>One</description></item><item><title>Second</title><link>https://example.test/2</link><guid>b</guid><description>Two</description></item></channel></rss>")
    result == {
        title: "Café",
        entries: [
            { title: "First", link: "https://example.test/1", id: "a", summary: "One" },
            { title: "Second", link: "https://example.test/2", id: "b", summary: "Two" },
        ],
    }
}

expect {
    result = App.parse_feed("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Updates</title><entry><title>Release</title><id>urn:release:1</id><link href=\"https://example.test/release\"/><summary>Résumé</summary></entry></feed>")
    result == {
        title: "Updates",
        entries: [
            { title: "Release", link: "https://example.test/release", id: "urn:release:1", summary: "Résumé" },
        ],
    }
}

expect App.parse_feed("<html><item><title>Not RSS</title></item></html>") == { title: "", entries: [] }

expect {
    result = App.parse_feed("<rss><channel><title>Truncated</title><item><title>Complete</title></item><item><title>Incomplete</title>")
    result == {
        title: "Truncated",
        entries: [{ title: "Complete", link: "", id: "", summary: "" }],
    }
}

expect {
    result = App.parse_feed("<rss><channel><item><title>First item</title></item></channel></rss>")
    result == { title: "", entries: [{ title: "First item", link: "", id: "", summary: "" }] }
}

expect {
    result = App.parse_feed("<feed><entry><title>First Atom entry</title><id>one</id></entry></feed>")
    result == { title: "", entries: [{ title: "First Atom entry", link: "", id: "one", summary: "" }] }
}

expect App.parse_feed("<feed><title>Quiet feed</title></feed>") == { title: "Quiet feed", entries: [] }

first_entry_link : Str -> Str
first_entry_link = |xml| match List.first(App.parse_feed(xml).entries) {
    Ok(entry) => entry.link
    Err(_) => "(no entry)"
}

expect first_entry_link("<feed><entry><link rel=\"self\" href=\"/api\"/><link href=\"/mp3\" rel=\"enclosure\"/><link rel=\"alternate\" href=\"/article\"/></entry></feed>") == "/article"
expect first_entry_link("<feed><entry><summary><a href=\"/other\">Other</a></summary><linker href=\"/wrong\"/><link data-href=\"/not\" title='x > y' href = '/correct'/></entry></feed>") == "/correct"
expect first_entry_link("<feed><entry><link rel=\"via\" href=\"/external\"/></entry></feed>") == ""
expect first_entry_link("<feed><entry><link href=\"/first\"/><link rel=\"alternate\" href=\"/second\"/></entry></feed>") == "/first"

expect first_entry_link("<feed><entry><link href=\"/items?a=1&amp;b=2&amp;c=3\"/></entry></feed>") == "/items?a=1&b=2&c=3"

expect first_entry_link("<rss><channel><item><link>/items?a=1&amp;b=2</link></item></channel></rss>") == "/items?a=1&b=2"

expect first_entry_link("<feed><entry><link href=\"/items?note=R&amp;amp;D&amp;other=%26amp%3B\"/></entry></feed>") == "/items?note=R&amp;D&other=%26amp%3B"

expect {
    first = "<item><title>最初</title><guid>first</guid></item>"
    middle = "<item><title>Milieu é</title><guid>middle</guid></item>"
    last = "<item><title>শেষ</title><guid>last</guid></item>"
    hidden = "<item><title>Over the limit</title><guid>hidden</guid></item>"
    xml = Str.join_with(List.concat(["<rss><channel><title>Éditions</title>", first], List.concat(List.repeat(middle, 98), [last, hidden, "</channel></rss>"])), "")
    result = App.parse_feed(xml)
    result.title == "Éditions" and List.map(result.entries, |entry| entry.id) == List.concat(["first"], List.concat(List.repeat("middle", 98), ["last"]))
}

expect {
    result = App.parse_feed("<feed><entry xml:lang='fr' note='α > β'><title>Actualité</title><id>un</id></entry><entry><title>Second</title><id>deux</id></entry></feed>")
    result.title == "" and List.map(result.entries, |entry| entry.id) == ["un", "deux"] and
        List.map(result.entries, |entry| entry.title) == ["Actualité", "Second"]
}

expect {
    result = App.parse_feed("<rss><channel><title>Daily</title><item/><item xml:lang='en' /><itemized><title>Not an item</title></itemized><item xml:lang='en'><title>First real item</title><guid>one</guid></item></channel></rss>")
    result == { title: "Daily", entries: [{ title: "First real item", link: "", id: "one", summary: "" }] }
}

expect {
    result = App.parse_feed("<feed><title>Empty</title><entry xml:lang='en'/><entry /></feed>")
    result == { title: "Empty", entries: [] }
}

expect {
    result = App.parse_feed("<!-- migrated from <feed> --><rss><channel><title>Daily<!-- editorial --> Notes</title><!-- <item><title>Draft</title></item> --><item><title>Released</title><guid>one</guid></item></channel></rss>")
    result == { title: "Daily Notes", entries: [{ title: "Released", link: "", id: "one", summary: "" }] }
}

expect {
    result = App.parse_feed("<feed><title>Updates</title><entry><title>Live</title><summary><![CDATA[Keep <!-- this literal text -->]]></summary></entry><!-- <entry><title>Unfinished</title></entry>")
    result == { title: "Updates", entries: [{ title: "Live", link: "", id: "", summary: "<![CDATA[Keep <!-- this literal text -->]]>" }] }
}

expect {
    result = App.parse_feed("<feed><title type='text'>Éditions</title><entry><title type='text' xml:lang='fr'>Actualité</title><id>release</id><summary type='text'>Résumé du jour</summary></entry></feed>")
    result == { title: "Éditions", entries: [{ title: "Actualité", link: "", id: "release", summary: "Résumé du jour" }] }
}

expect {
    result = App.parse_feed("<rss><channel><title xml:lang='en'>Daily news</title><item><title xml:lang='en'>Morning edition</title><guid>one</guid><description xml:lang='en'>Contents</description></item></channel></rss>")
    result == { title: "Daily news", entries: [{ title: "Morning edition", link: "", id: "one", summary: "Contents" }] }
}

expect App.parse_feed("<rssArchive><item><title>Not a feed</title></item></rssArchive>") == { title: "", entries: [] }

expect App.parse_feed("<html><feed><entry><title>Nested example</title></entry></feed></html>") == { title: "", entries: [] }

expect {
    xml = "﻿  <?xml version='1.0' encoding='UTF-8'?>\n<!-- source note --><rss version='2.0'><channel><title>Real feed</title><item><title>First</title></item></channel></rss>"
    result = App.parse_feed(xml)
    result == { title: "Real feed", entries: [{ title: "First", link: "", id: "", summary: "" }] }
}

expect {
    xml = "<rss><channel><title>News</title><item><title>First</title><description><![CDATA[A </item> B </description> C]]></description><guid>first</guid></item><item><title>Next</title><guid>next</guid></item></channel></rss>"
    result = App.parse_feed(xml)
    result == {
        title: "News",
        entries: [
            { title: "First", link: "", id: "first", summary: "<![CDATA[A </item> B </description> C]]>" },
            { title: "Next", link: "", id: "next", summary: "" },
        ],
    }
}

expect {
    xml = "<feed><title>Updates</title><subtitle><![CDATA[<entry><id>ghost</id></entry>]]></subtitle><entry><title>Real</title><id>real</id><summary><![CDATA[<link href='/not-a-link'/>]]></summary><link href='/article'/></entry></feed>"
    result = App.parse_feed(xml)
    result == {
        title: "Updates",
        entries: [{ title: "Real", link: "/article", id: "real", summary: "<![CDATA[<link href='/not-a-link'/>]]>" }],
    }
}

expect {
    xml = "<feed><title>Real feed</title><entry><id>first</id><summary><![CDATA[Not </feed> yet]]></summary></entry></feed><feed><entry><id>trailing</id></entry></feed>"
    result = App.parse_feed(xml)
    result.title == "Real feed" and List.map(result.entries, |entry| entry.id) == ["first"]
}

expect {
    xml = "<rss><channel></channel></rss><title>Trailer</title><item><guid>trailing</guid></item>"
    App.parse_feed(xml) == { title: "", entries: [] }
}

expect {
    xml = "<?xml version='1.0'?><?feed-hint <rss><title>Ghost</title> ?><feed><title>Real</title><?index <entry><id>phantom</id></entry> ?><entry><id>visible</id><summary><![CDATA[Keep <?literal data?>]]></summary></entry></feed>"
    feed = App.parse_feed(xml)
    feed == { title: "Real", entries: [{ title: "", link: "", id: "visible", summary: "<![CDATA[Keep <?literal data?>]]>" }] }
}

expect {
    xml = "<rss><channel><title>News</title><item><guid>real</guid><description>A<?index </description><guid>fake</guid> ?>B</description></item><?incomplete <item><guid>ghost</guid></item>"
    feed = App.parse_feed(xml)
    feed == { title: "News", entries: [{ title: "", link: "", id: "real", summary: "AB" }] }
}

expect {
    xml = "<feed><entry><source xml:lang='en'><title>Upstream</title><id>remote-feed</id><link href='/upstream'/></source><title>Own article</title><id>own-entry</id><link href='/article'/></entry></feed>"
    result = App.parse_feed(xml)
    result.entries == [{ title: "Own article", id: "own-entry", link: "/article", summary: "" }]
}

expect {
    xml = "<feed><entry><summary><![CDATA[A literal <source> example]]></summary><link rel='self' href='/entry.xml'/><source><link href='/parent-feed'/></source><id>own-entry</id></entry></feed>"
    result = App.parse_feed(xml)
    result.entries == [{ title: "", id: "own-entry", link: "", summary: "<![CDATA[A literal <source> example]]>" }]
}

expect {
    xml = "<feed><title>é</title></feed>"
    exact = Str.count_utf8_bytes(xml)
    match (App.parse_feed_with_limit(xml, exact), App.parse_feed_with_limit(xml, exact - 1)) {
        (Ok(parsed), Err(TooManySourceBytes)) => parsed.title == "é" and List.is_empty(parsed.entries)
        _ => Bool.False
    }
}
expect {
    significant = "<rss><channel><title>News</title></channel></rss>"
    padded = Str.concat("<!-- extra -->", significant)
    match (App.parse_feed_with_limit(padded, Str.count_utf8_bytes(significant)), App.parse_feed_with_limit("", 0)) {
        (Err(TooManySourceBytes), Ok(empty)) => empty.title == "" and List.is_empty(empty.entries)
        _ => Bool.False
    }
}

expect {
    xml = "<rss><channel><image><url>/logo.png</url><title>Logo label</title><link>/</link></image><title>Éditions</title><item><title>Article</title><guid>one</guid></item></channel></rss>"
    App.parse_feed(xml) == {
        title: "Éditions",
        entries: [{ title: "Article", id: "one", link: "", summary: "" }],
    }
}

expect {
    xml = "<rss><channel><image><title>Logo only</title></image><item><guid>one</guid></item></channel></rss>"
    result = App.parse_feed(xml)
    result.title == "" and List.map(result.entries, |entry| entry.id) == ["one"]
}

expect {
    xml = "<rss><title>Outside</title><item><guid>before</guid></item><channel lang='en'><title>Actual</title><item><guid>inside</guid><description><![CDATA[Not </channel> yet]]></description></item></channel><item><guid>after</guid></item></rss>"
    feed = App.parse_feed(xml)
    feed == { title: "Actual", entries: [{ title: "", id: "inside", link: "", summary: "<![CDATA[Not </channel> yet]]>" }] }
}

expect App.parse_feed("<rss><title>Outside</title><item><guid>ghost</guid></item></rss>") == { title: "", entries: [] }

expect {
    feed = App.parse_feed("<rss><channel><textInput><title>Search</title><description>Find a story</description><name>q</name><link>https://example.test/search</link></textInput><image><title>Logo</title></image><title>Channel bulletin</title><item><title>Story</title><link>https://example.test/story</link></item></channel></rss>")
    match List.first(feed.entries) {
        Ok(entry) => feed.title == "Channel bulletin" and List.len(feed.entries) == 1 and entry.title == "Story" and entry.link == "https://example.test/story"
        Err(_) => Bool.False
    }
}

expect {
    feed = App.parse_feed("<rss><channel><textInput><title>Search</title><description>Find a story</description><name>q</name><link>https://example.test/search</link></textInput><item><title>Story</title></item></channel></rss>")
    feed.title == "" and List.len(feed.entries) == 1
}
