# Run a live game

Extract the room ZIP into a fresh folder. From that folder, use the Wrangler
4 CLI with Node 22 or later for a local preview.

```sh
wrangler dev --local --ip 127.0.0.1 --port 8787
```

Open [the course](http://127.0.0.1:8787/try/live/). Choose **Start solo** to play
alone or **Download** for an offline HTML copy. To check the local Durable
Object, choose **Cloud room**, copy the link into a private window and select
**Join cloud room**. Both seats must join before the timer starts.

**Pair tabs** uses two visible windows in one browser profile. **Iroh peer**
connects two browsers through a relay. Keep the inviting window active. A
loopback link only works on the same machine. Other devices need an HTTPS
origin they can both reach. Only choose Iroh to opt into relay traffic.

The Worker uses one ephemeral room per app and invitation. Treat links as
private. Anyone with the link can take an open seat. Rooms close when empty
or after 30 minutes. Refreshing both clients loses the run.

The ZIP includes the Worker, a Durable Object migration, static assets and
the Iroh license notices. It contains no account settings or credentials.
Review the generated service name and bindings before using a Cloudflare
account. Building the archive and running locally leave production unchanged.
To change rules or visuals, edit the source project and build the room again.
