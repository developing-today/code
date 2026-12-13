# Linked discussions in ID

Users should be able to discuss a link from different apps, quote a comment in
the forum and follow it back to the original object. Changing the app used to
read a discussion must preserve its destination and audience.

## Design

Use one explicit target field shared by public graph events, member chat and
native signed chat. A target can be an absolute HTTP(S) URL, a canonical graph
object ID, or an ID URI such as `id:app/notes`. Preserve queries and fragments
because they can select different resources. Never scrape a link or infer a
public target from a local file, draft, private destination or the full app URL.
A public post can expose every byte of a pasted link. Make this visible.

Keep replies inside a conversation. A quote is a separate reference to an
existing post, with attribution resolved by the reader's trusted store.
Categories and image references belong to the message, so retries must bind
them into its identity. Preserve existing plain-text clients and pack digests.

## Audiences

* Public messages use Launchpad's existing authenticated publisher and public
  graph. Anonymous readers can read and copy published content.
* Hosted groups use a separate authenticated route and storage. Current
  members see group history, including posts from before they joined. The
  operator can read the data. Removal blocks future reads, and recipients
  may retain prior copies.
* Native peers use ID's existing signed chat and group policy. There is no
  automatic bridge from a restricted conversation into public rooms. A shared
  target is an address, never evidence of permission to read a message.

## Verified when

A public message can be opened from a second app, replied to, filtered and
quoted in a forum topic with a working source link. Real Worker tests should
confirm graph edge direction, legacy responses, retries, scoped reads, and
denial before joining or after removal. Native tests should exchange events
between peers and verify group, target and reply resolution. Browser tests
should verify mobile composition, rendering and explicit destination handling.
