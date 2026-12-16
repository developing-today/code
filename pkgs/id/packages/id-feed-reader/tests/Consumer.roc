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
