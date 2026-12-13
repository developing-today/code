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

- Public messages use Launchpad's existing authenticated publisher and public
  graph. Anonymous readers can read and copy published content.
- Hosted groups use a separate authenticated route and storage. Current
  members see group history, including posts from before they joined. The
  operator can read the data. Removal blocks future reads, and recipients
  may retain prior copies.
- Native peers use ID's existing signed chat and group policy. There is no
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

---

## 2026-12-13T01-20-00Z Update on graph actions and topic copies

### Embed a conversation in a hosted app

Each public app can open the same conversation as Chat or Forum. Use a
stable public target. Keep personal links, game invitation tokens, file
paths and the host page's own query string out of the target.

```html
<script type="module" src="/try/community/embed.mjs"></script>
<id-discussion target="id:app/orchard" mode="forum"></id-discussion>
```

An application that controls its own view lifetime can mount the same UI
programmatically. Give each instance a container connected to the document.

```js
import { mountDiscussion } from "/try/community/embed.mjs";

const stop = mountDiscussion(document.querySelector("#conversation"), {
  target: "id:app/orchard",
  mode: "chat",
});
// When the host leaves this view, call stop().
```

Both forms accept an optional `thread` containing the original post's full
descriptor ID. The thread must match the specified target. A custom element
releases listeners and timers when removed. Each instance owns its composer
and cursor and leaves the surrounding page's route alone. The public mount
requires a marked Launchpad page and a same-origin chain of public frames.
An explicit peer, offline or private destination disables public operation.
Use **Discuss this app** in a dedicated game to open a dialog in place, or
open the link in another tab. Signing in is required to post.

### Pull once or follow a topic

In a public room, open **Following & offline**. **Pull once** checks the
latest posts without saving them. **Follow this discussion** remembers the
room, the selected target, and a category or an open thread. Opening a
thread selects its parent and direct replies. The **With images** display
filter and **Save image files** storage option are independent. Saved copies
belong to this browser profile. Other users of the same profile can read
them after sign-out. Only public posts are eligible.

The first pull takes up to eight recent events. Catch-up follows the
increasing sequence cursor in pages of eight. A thread keeps its parent
pinned. Each snapshot retains the newest 32 posts or 3 MiB of content per
topic, whichever fits, with at most eight subscriptions. A failed check
leaves the previous cursor and data intact. While a public page is visible
and online, the poller schedules normal checks roughly once a minute per
topic, catches up faster and backs off after failures. Closing Launchpad
stops the poller. An already loaded page can read saved posts without a
connection. Opening Launchpad from scratch still requires its web assets.
Unfollowing removes the local copy. It has no effect on the publisher.

Applications can also call `createReplica({guard, signal})` from
`/try/community/replica.mjs`. Supply a current connection guard such as
`pageConnected` from `/try/community/panel.mjs`. Use `preview(scope)`
for an ephemeral read, `follow(scope)` then `pull(scope)` for an immediate
saved copy, and `read(scope)` to reopen it. A scope looks like
`{room:"links",target:"id:app/orchard",category:"fruit",images:true}`.
Only start a poller in a host that does not already run the shared one.

### Publish and inspect graph actions

Each new public publication has a JSON descriptor labeled
`id.public-action/v1`. The idempotent action names its verb, publishing
account, room, primary object, target, subject descriptor, category, parent,
quotation, image and additional referenced objects. Server event sequence
and time are separate from identity. A collection uploaded with more bytes
can hydrate its existing reference. Retrying with the same nonce and inputs
returns the same IDs. Existing messages remain readable without a bulk
rewrite. A historical read can have no action ID.

```js
import { publishAction, actionsFor, pullObject, pullBytes, referencePack } from "/try/community/objects.mjs";

// Called after a deliberate public share. Get viewer from the signed-in
// room response and retain this request object across retries.
const share = {
  viewer,
  nonce: crypto.randomUUID(),
  verb: "app.orchard.harvest",
  target: "id:app/orchard",
  category: "fruit",
  text: "Picked a pear",
  image: publicImageID,
  refs: [publicTreeID],
};
const published = await publishAction(share);
const post = await pullObject(published.action, { images: true });
const uses = await actionsFor(publicImageID, { verb: share.verb });
const imageBytes = await pullBytes(publicImageID);
const portableReferences = referencePack(post);
```

Use `imageData` with a static PNG or JPEG data URL instead of `image` for a
new picture. Up to eight unique additional public IDs are accepted.
Application-defined verbs start with `app.`. A custom action describes a
publisher's claim. It does not grant permissions or establish game state.
Do not automatically publish clicks, private activity, saves or drafts.

| GET parameter on `/try/graph/api` | Result                                                                                            |
| --------------------------------- | ------------------------------------------------------------------------------------------------- |
| `room=links&details=1&target=…`   | Event rows with optional action and image IDs                                                     |
| `pull=…`                          | Post or action ID to the primary descriptor, text, action, direct references and edges            |
| `actionsFor=…`                    | Authoritative publications referencing the object. Supports `verb`, `before`, `after` and `limit` |
| `node=…&activity=1`               | Include incoming publication links in normal adjacency queries                                    |
| `id=…` or `blob=…`                | Inspect an individual descriptor or retrieve its file content                                     |

Opt in to `?details=1` on POST for the returned action and image IDs.
Imported graph edges cannot create a publication record. The browser checks
BLAKE3 identifiers, direct edges and requested content before saving. The
publishing server remains the authority for hosted authorship. **Graph
references** shows the IDs, copy and discussion controls and the portable
reference export. Export requires a closed one-hop graph. Nested collections
and unresolved edges need separate handling in Connections.

### Membership boundaries

In Groups the `post` operation accepts `quote` from the same group and
`image` as a previously stored group image UUID or `{data,alt}`, where
`data` is base64 PNG. The client converts JPEG or PNG locally. The server
limits each image to 192 KiB and 1,280 pixels per side and the group's total
to 32 MiB. Use the member-only `object` and `media` operations with the
current viewer, group and UUID. Traversal supports incoming and outgoing
reply, image and quote edges. These UUIDs are private to group storage.
Neither public packs nor public topic copies include group records.

### Native signed history

Use **Query or download this discussion graph** in group chat. For API
clients, POST the following fields to `/api/talk/discussions` on the
authenticated native node. Replace the group placeholder with its hex ID.

```json
{
  "action": "graph",
  "group": "<group hex>",
  "target": "id:app/orchard",
  "category": "fruit",
  "limit": 40,
  "query": "MATCH (m)-[e:embeds]->(i) RETURN m.event AS post, i.content AS image"
}
```

Omit the query to read the graph or request `format:"pack"` to download its
portable references. Message text is opt-in via `includeText:true`. The
selection digest identifies that page's graph. A query sees only the page
of up to 200 messages selected before evaluation. Reuse the returned
`area` and `before` on later pages. A category requires a target. The
canonical `id-willow/v1` area intersects the group namespace with the
discussion path, target content ID and optional category. It supplies a
selection filter over verified p2panda events. The existing Iroh range
exchange still synchronizes the wider plaintext log. The projection does
not implement a Willow network session, confidential group transport, or
automatic peer image retrieval.
