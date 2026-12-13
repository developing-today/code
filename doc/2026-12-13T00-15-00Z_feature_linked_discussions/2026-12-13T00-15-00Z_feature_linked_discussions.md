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


---

## 2026-12-13T00-22-00Z Update on using the interfaces

### Launchpad

In Chat or Forum, open **Discuss a link or object**. Paste a public URL, a
graph ID, or an ID reference. Open the same conversation in either app with
**Read as forum** or **Read as chat**. Use **Reply** for the same branch,
**Comments** for a separate conversation about that post as an object, and
**Quote in forum** to start a new topic with its source attached. Image
uploads in the composer are re-encoded by the browser. The server accepts
static PNG/JPEG up to 512 KiB, 4096 pixels per side, and 12 megapixels.

Browser app authors can import `discussionURL(target, forum = false)` and
`quoteURL(postId)` from `/try/community/discussion.mjs`. Both return paths
on the same host. Offer these paths as deliberate user actions. The caller
must honor explicit peer, offline and private destinations. Never build a
public link from the user's entire current location.

```javascript
import { discussionURL } from "/try/community/discussion.mjs";
const target = "id:app/notes";
chat.href = discussionURL(target);
topics.href = discussionURL(target, true);
```

For a graph object, supply its descriptor ID. Connections exposes this
action only on objects in a successfully published or fetched pack.
Use the URI `id:object/<64 lowercase hex>` for an ID object handle. A file's
content digest and an object descriptor are distinct. Pasting an arbitrary
unpublished hash into Launchpad does not publish the file.

Use `GET /try/graph/api?room=links&details=1&target=...` with a URL-encoded
target. Optional filters include `category`, `images=1`, `topics=1`, or
`thread=<post ID>`. To find forum topics citing a comment use `room=forum` and `quoting=<post ID>`. The **Quoted in Forum** control resolves these publication records on demand. Results include the signed-in viewer or null. Page by
sequence with `before` or `after`. Query `id=<ID>&details=1` to resolve a
source. Existing clients can omit `details` to retain their original fields.

Publish JSON to the same endpoint with a same-origin session. Keep the
nonce and all fields unchanged on a retry. Use `room`, `text`, `nonce` and
the expected `viewer`. Optional fields are `target`, `category`, `quote`,
`replyTo` and either `image` (published file descriptor) or `imageData`
(data URL). Room events establish attribution. A link in an imported pack
does not grant authorship. A reply inherits the target and category. A
forum quote points to the original public event and retains its target.
URL and ID URI targets become text descriptors. Comment, reply, quote and
image edges point from the post to their referents. Category is a property.

### Member-only hosted chat

Open **Groups** in the discussion panel after signing in. The owner creates
a group. Each invitee opens Groups, expands **My Launchpad ID** and shares
that ID with the owner. The owner adds the ID under **Members**. The
owner can remove members and a member can leave. Opening the public
discussion of a link does not join a group that discusses the same link.

The same-origin `/try/community/circles` route lists the current account's
groups and accepts JSON operations `create`, `add`, `remove`, `read` and
`post` with the expected viewer. Filtered reads put the target and category
in the request body. Messages, UUIDs and per-group cursors stay in the
catalog's separate SQLite tables. This interface accepts text, targets,
categories and in-group replies. Public quote and media APIs have no access
to these tables.

### Native ID

At `/talk/threads?group=<group hex>` open **Group chat**. The object form
of this page supplies the object's ID as the initial target. The node signs
the message, and existing event range sync can replicate it to another
node. The member projection checks the visible history and the typed links.
A reference whose source is unavailable cannot resolve outside that history.

**Native signed chat is not confidential.** The raw event sync protocol
can replicate the whole event log to other peers. Its default pull policy
is open. Group membership filters the application view. Do not place
secrets in this log. The hosted group's separate access rules do not
apply to native events.

`POST /api/talk/discussions` receives `group`, `target`, `text`, and optionally
`category`, `replyTo`, `quote` and `image`. Event IDs are 64 hex characters.
Image references name raw BLAKE3 content. They do not upload a file or
grant access. The encoded message, including its `id.discussion.v1` marker,
must fit in 2,048 bytes. `GET` takes a group plus optional `id`, `target`,
`category`, `limit` and `before`. It returns a page in causal order and an
older-page cursor. The current implementation projects the visible signed
timeline before pagination. Keep large-history indexing as a separate
performance consideration.

### Verification commands

From `pkgs/id-explorer` with Node 24, the package dependencies, Playwright
Core and Chromium available, run the following on a Fleet runner.

```sh
node --test test/{discussion,community-panel,circles,public-graph,remote-pack,pack,identity}.test.mjs
CHROME_BIN=$(command -v chromium) node test/discussion-browser.mjs
```

From `pkgs/id` use `cargo test --locked -p id-events -p id-web --lib discussion`.
The replica fixture tests signed exchange and exclusions. A second fixture
uses two Iroh endpoints over loopback, with relays disabled, to exchange
a comment and its quote. Internet relay traversal and live deployment
require separate verification.
