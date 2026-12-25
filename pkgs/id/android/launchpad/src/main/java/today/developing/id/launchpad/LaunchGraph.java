package today.developing.id.launchpad;

import java.io.IOException;
import java.io.UnsupportedEncodingException;
import java.net.URI;
import java.net.URLEncoder;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Pattern;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** A read-only projection. Graph identity never depends on display labels. */
final class LaunchGraph {
    static final String ROOT = "home";
    static final Pattern ROOM = Pattern.compile("[a-z0-9][a-z0-9_-]{0,47}");
    private static final Pattern ID = Pattern.compile("content/raw-blake3-256\\.[0-9a-f]{64}");
    private static final String API = "/try/graph/api?";
    static final int MAX_PACK_BYTES = (8 << 20);
    static final int MAX_PAGE_CACHE_BYTES = (2 << 20);
    static final int MAX_PACK_OBJECTS = 250;
    private static final String PACK = "id.graph-pack/v1\n";
    static final int MAX_PACK_OBJECTS = 250;
    static final int MAX_PAGE_CACHE_BYTES = 2 << 20;
    private static final char[] HEX_CHARS = "0123456789abcdef".toCharArray();

    static boolean isValidRoomName(String name) {
        return name != null && ROOM.matcher(name).matches();
    }

    static boolean isValidContentId(String id) {
        return id != null && ID.matcher(id).matches();
    }

    static boolean isSupportedPackHeader(String header) {
        return PACK.equals(header) || "id.graph-pack/v2\n".equals(header);
    }

    static String shortContentId(String id) {
        return isValidContentId(id) ? id.substring(id.length() - 8) : "";
    }

    static String roomKey(String name) {
        return "room:" + name;
    }

    static String packKey(String id) {
        return "pack:" + id;
    }

    static String postKey(String room, String id) {
        return "post:" + room + ":" + id;
    }
    final Map<String, Node> nodes = new LinkedHashMap<>();

    static final class Node {
        final String key, kind, title;
        String detail = "", path = "", request = "", listing = "";
        JSONObject launchable;
        boolean loaded;
        long cursor;
        final Map<String, Edge> links = new LinkedHashMap<>();

        Node(String key, String kind, String title) {
            this.key = key;
            this.kind = kind;
            this.title = title;
        }

        void link(String label, Node target) {
            links.put(label + '\0' + target.key, new Edge(label, target));
        }

        boolean hasLinks() {
            return !links.isEmpty();
        }

        int linkCount() {
            return links.size();
        }

        boolean isLaunchable() {
            return launchable != null;
        }
    }

    static final class Edge {
        final String label;
        final Node target;
        Edge(String label, Node target) {
            this.label = label;
            this.target = target;
        }

        String accessibilityLabel(String visibleTitle) {
            int count = target.links.size();
            return label + ", " + target.kind + ", " + visibleTitle + ", " + count
                    + (count == 1 ? " loaded connection" : " loaded connections");
        }
    }

    private static void pair(Node a, String to, Node b, String from) {
        a.link(to, b);
        b.link(from, a);
    }

    private Node node(String key, String kind, String title) {
        return nodes.computeIfAbsent(key, ignored -> new Node(key, kind, title));
    }

    static String encode(String s) {
        try {
            return URLEncoder.encode(s, "UTF-8").replace("+", "%20");
        } catch (UnsupportedEncodingException impossible) {
            throw new AssertionError(impossible);
        }
    }

    private Node publisher(String name) {
        Node n = node("publisher:" + name, name.startsWith("g-") ? "Group" : "Publisher", name);
        n.path = "/try/store/?publisher=" + encode(name);
        return n;
    }

    private static String roomPath(String room) {
        if ("connections".equals(room)) return "/try/graph/";
        String app = "chat".equals(room) ? "irc" : "phpbb";
        return "/try/player/?app=" + app + "&room=" + room;
    }

    static boolean isValidRoomName(String name) {
        return name != null && ROOM.matcher(name).matches();
    }

    static boolean isValidContentId(String id) {
        return id != null && ID.matcher(id).matches();
    }

    int nodeCount() {
        return nodes.size();
    }

    boolean containsNode(String key) {
        return key != null && nodes.containsKey(key);
    }

    Node room(String name) {
        if (name == null || !ROOM.matcher(name).matches()) throw new IllegalArgumentException("Invalid room");
        Node room = node("room:" + name, "Public room", "#" + name);
        room.path = roomPath(name);
        room.request = API + "room=" + name;
        return room;
    }

    LaunchGraph(JSONArray listings) {
        Node home = node(ROOT, "Explore", "ID graph");
        home.detail = "Follow a connection, search loaded items or enter #room to visit a public room.";
        Node apps = node("apps", "Directory", "Apps");
        Node platforms = node("platforms", "Directory", "Platforms");
        Node rooms = node("rooms", "Directory", "Public rooms");
        Node people = node("publishers", "Directory", "Publishers");
        Node capabilities = node("capabilities", "Directory", "Capabilities");
        for (Node section : new Node[]{apps, rooms, platforms, people, capabilities})
            home.link("Explore", section);
        for (String name : new String[]{"chat", "forum", "connections"})
            rooms.link("Browse", room(name));

        // Index listings first so a host can precede or follow its guests.
        int listingCount = listings == null ? 0 : listings.length();
        for (int i = 0; i < listingCount; i++) {
            JSONObject item = listings.optJSONObject(i);
            if (item == null || item.optBoolean("hidden") || item.optString("id").isEmpty()) continue;
            String id = item.optString("id");
            boolean platform = "platform".equals(item.optString("kind"));
            Node app = node("listing:" + id, platform ? "Platform" : "App", item.optString("title", id));
            app.listing = id;
            // Reuse the host policy. Publisher links and sharded releases
            // always go through the full store review and selection flow.
            if (Catalog.validId(id) && !Catalog.listingUrl(id).equals(Catalog.destination(item, null)))
                app.launchable = item;
            app.detail = item.optString("description");
            (platform ? platforms : apps).link(item.optString("namespace"), app);
        }
        for (int i = 0; i < listingCount; i++) {
            JSONObject item = listings.optJSONObject(i);
            if (item == null || item.optBoolean("hidden")) continue;
            Node app = nodes.get("listing:" + item.optString("id"));
            if (app == null) continue;
            Node author = publisher(item.optString("namespace"));
            people.link("Browse", author);
            pair(app, "Published by", author, "Published");
            String room = Catalog.discussion(item);
            if (room != null) {
                pair(app, "Discuss", room(room), "About");
                rooms.link("Browse", room(room));
            }
            for (String field : new String[]{"platforms", "required", "optional"}) {
                JSONArray values = item.optJSONArray(field);
                if (values == null) continue;
                for (int j = 0; j < values.length(); j++) {
                    String value = values.optString(j);
                    if (value.isEmpty()) continue;
                    if ("platforms".equals(field)) {
                        Node host = nodes.get("listing:" + value);
                        if (host == null || !"Platform".equals(host.kind))
                            host = node("target:" + value, "Target", value);
                        if (host != app) pair(app, "Supports", host, "Supported by");
                    } else {
                        Node cap = node("cap:" + value, "Capability", value);
                        capabilities.link("Browse", cap);
                        boolean required = "required".equals(field);
                        pair(app, required ? "Requires" : "Optional", cap, required ? "Required by" : "Optional for");
                    }
                }
            }
        }
    }

    List<Edge> search(String input) {
        String query = input == null ? "" : input.trim().toLowerCase(Locale.ROOT);
        List<Edge> results = new ArrayList<>();
        if (query.startsWith("#") && ROOM.matcher(query.substring(1)).matches()) {
            String key = "room:" + query.substring(1);
            // A partial search must not create a history of room names.
            results.add(new Edge("Visit", nodes.getOrDefault(key, new Node(key, "Public room", query))));
        }
        for (Node n : nodes.values()) {
            if (n.title.equals(query) && "Public room".equals(n.kind)) continue;
            if (n.title.toLowerCase(Locale.ROOT).contains(query)
                    || n.key.toLowerCase(Locale.ROOT).contains(query)
                    || n.detail.toLowerCase(Locale.ROOT).contains(query))
                results.add(new Edge(n.kind, n));
        }
        return results;
    }

    Node resolve(Node n) {
        if (n == null || n.key == null) throw new IllegalArgumentException("Invalid node");
        if (nodes.containsKey(n.key)) return nodes.get(n.key);
        if (!n.key.startsWith("room:")) throw new IllegalArgumentException("Unknown node");
        return room(n.key.substring("room:".length()));
    }

    /** Return a native graph key, never a URL or executable app action. */
    static String shared(String text) {
        try {
            URI uri = Catalog.publicLink(text);
            if (uri == null) return null;
            Map<String, String> q = Catalog.parameters(uri);
            if (q == null) return null;
            if ("/try/graph/".equals(uri.getRawPath())) {
                if (q.isEmpty()) return "room:connections";
                String pack = q.remove("pack");
                return q.isEmpty() && pack != null && ID.matcher(pack).matches() ? "pack:" + pack : null;
            }
            if (!"/try/player/".equals(uri.getRawPath())) return null;
            String app = q.remove("app"), room = q.remove("room"), thread = q.remove("thread");
            if (!q.isEmpty() || !("phpbb".equals(app) || "irc".equals(app))
                    || !Catalog.validRoom(room) || "connections".equals(room)
                    || thread == null || !ID.matcher(thread).matches()) return null;
            return "post:" + room + ":" + thread;
        } catch (IOException | IllegalArgumentException invalid) {
            return null;
        }
    }

    /** Rebuild public routes after process death without persisting downloaded contents. */
    Node destination(String key) {
        Node existing = nodes.get(key);
        if (existing != null || key == null) return existing;
        String[] parts = key.split(":", 3);
        if (parts.length == 2 && "room".equals(parts[0]) && Catalog.validRoom(parts[1]))
            return room(parts[1]);
        if (parts.length == 2 && "pack".equals(parts[0]) && ID.matcher(parts[1]).matches())
            return collection(parts[1], "Collection");
        if (parts.length == 3 && "post".equals(parts[0]) && Catalog.validRoom(parts[1])
                && !"connections".equals(parts[1]) && ID.matcher(parts[2]).matches())
            return post(parts[1], parts[2], "");
        return null;
    }

    private Node collection(String id, String title) {
        Node n = node(packKey(id), "Collection", title + " · " + shortContentId(id));
        n.request = API + "pack=" + encode(id) + "&full=0";
        n.path = "/try/graph/?pack=" + encode(id);
        n.link("In room", room("connections"));
        return n;
    }

    private Node post(String room, String id, String text) {
        Node n = node(postKey(room, id), "Public post", "Post · " + shortContentId(id));
        n.request = API + "room=" + room + "&thread=" + encode(id);
        n.path = roomPath(room) + "&thread=" + encode(id);
        if (!text.isEmpty()) n.detail = text;
        return n;
    }

    private Node event(String room, JSONObject item) {
        if (item == null) return null;
        String id = item.optString("id");
        JSONObject object = item.optJSONObject("object");
        if (!ID.matcher(id).matches() || object == null) return null;
        Node n;
        if ("pack".equals(object.optString("kind"))) {
            n = collection(id, object.optString("label"));
        } else {
            String text = item.optString("text");
            n = post(room, id, text.isEmpty() ? object.optString("label") : text);
            String reply = item.optString("replyTo");
            if (ID.matcher(reply).matches()) pair(n, "Reply to", post(room, reply, ""), "Reply");
        }
        String actor = item.optString("actor");
        if (!actor.isEmpty()) pair(n, "Shared by", publisher(actor), "Shared");
        n.link("In room", room(room));
        return n;
    }

    void addPage(Node selected, JSONObject page, boolean older) throws JSONException {
        JSONArray items = page.getJSONArray("items");
        String room = selected.key.split(":", 3)[1];
        event(room, page.optJSONObject("parent"));
        // Page 1 replaces the current timeline, subsequent pages append.
        // Other relationships (e.g. publisher and parent) stay intact.
        String relation = selected.key.startsWith("post:") ? "Reply" : "Shared";
        if (!older) selected.links.values().removeIf(edge -> relation.equals(edge.label));
        for (int i = 0; i < items.length(); i++) {
            Node child = event(room, items.optJSONObject(i));
            if (child != null) selected.link(relation, child);
        }
        selected.cursor = page.optLong("next", 0);
        selected.loaded = true;
    }

    /** The API checks the canonical digest. Only parse references, never blobs. */
    static JSONObject readPack(byte[] bytes) throws IOException, JSONException {
        if (bytes == null || bytes.length < PACK.length() + 4 || bytes.length > MAX_PACK_BYTES + PACK.length() + 4)
            throw new IOException("Invalid collection length");
        String header = new String(bytes, 0, PACK.length(), StandardCharsets.US_ASCII);
        ByteBuffer buf = ByteBuffer.wrap(bytes);
        buf.position(PACK.length());
        if (!isSupportedPackHeader(header) ||
                buf.getInt() != buf.remaining()) throw new IOException("Invalid references");
        JSONObject body = new JSONObject(StandardCharsets.UTF_8.newDecoder().decode(buf).toString());
        JSONObject objects = body.getJSONObject("objects");
        if (body.getBoolean("full") || objects.length() > MAX_PACK_OBJECTS) throw new IOException("Expected references");
        for (Iterator<String> ids = objects.keys(); ids.hasNext();) {
            String id = ids.next();
            if (!ID.matcher(id).matches()) throw new IOException("Unknown ID");
            JSONObject obj = objects.getJSONObject(id);
            switch (obj.getString("kind")) {
                case "file": break;
                case "link":
                    if (!objects.has(obj.getString("from")) || !objects.has(obj.getString("to")))
                        throw new IOException("Missing endpoint");
                    break;
                case "property":
                    if (!objects.has(obj.getString("subject"))) throw new IOException("Missing subject");
                    break;
                default: throw new IOException("Unknown object");
            }
        }
        return objects;
    }

    // Scope collection membership to the selected root. A shared object may have
    // different surrounding edges in another collection.
    void addPack(Node pack, JSONObject objects) throws JSONException {
        Map<String, Node> members = new LinkedHashMap<>();
        for (Iterator<String> ids = objects.keys(); ids.hasNext();) {
            String id = ids.next();
            JSONObject obj = objects.getJSONObject(id);
            String kind = obj.getString("kind");
            boolean file = kind.equals("file"), link = kind.equals("link");
            String title = obj.optString(file ? "label" : link ? "relation" : "key");
            Node n = node(pack.key + "/" + id, file ? "File" : link ? "Link" : "Property", title);
            n.detail = file ? obj.optString("format") + " · " + obj.optLong("size") + " bytes"
                    : obj.optString(link ? "note" : "value");
            n.path = pack.path;
            members.put(id, n);
            pair(pack, n.kind, n, "In collection");
        }
        for (String id : members.keySet()) {
            JSONObject obj = objects.getJSONObject(id);
            Node n = members.get(id);
            if ("link".equals(obj.optString("kind"))) {
                Node from = members.get(obj.getString("from")), to = members.get(obj.getString("to"));
                boolean both = obj.optBoolean("undirected");
                String label = obj.optString("relation");
                pair(from, (both ? "↔ " : "→ ") + label, to, (both ? "↔ " : "← ") + label);
                pair(n, both ? "Endpoint" : "From", from, "Link");
                pair(n, both ? "Endpoint" : "To", to, "Link");
            } else if ("property".equals(obj.optString("kind"))) {
                pair(n, "About", members.get(obj.getString("subject")), "Property");
            }
        }
        pack.loaded = true;
    }

    private static java.io.File pageCacheFile(java.io.File cacheRoot, String key) {
        if (cacheRoot == null || key == null || key.isEmpty()) return null;
        try {
            byte[] digest = java.security.MessageDigest.getInstance("SHA-256")
                    .digest(("launch-graph/v1\n" + key).getBytes(StandardCharsets.UTF_8));
            StringBuilder hex = new StringBuilder(32);
            for (int i = 0; i < 16; i++) {
                int b = digest[i] & 0xff;
                hex.append(HEX_CHARS[b >>> 4]).append(HEX_CHARS[b & 0x0f]);
            }
            java.io.File dir = new java.io.File(cacheRoot, "graph_cache");
            return new java.io.File(dir, hex + ".json");
        } catch (java.security.NoSuchAlgorithmException impossible) {
            return null;
        }
    }

    static void savePageCache(java.io.File cacheRoot, String key, JSONObject page) {
        if (page == null) return;
        java.io.File target = pageCacheFile(cacheRoot, key);
        if (target == null) return;
        java.io.File dir = target.getParentFile();
        if (dir != null && !dir.exists() && !dir.mkdirs()) return;
        java.io.File tmp = new java.io.File(dir, target.getName() + ".tmp");
        try {
            byte[] bytes = page.toString().getBytes(StandardCharsets.UTF_8);
            if (bytes.length > MAX_PAGE_CACHE_BYTES) return;
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(tmp)) {
                out.write(bytes);
            }
            if (!tmp.renameTo(target) && (!target.delete() || !tmp.renameTo(target))) {
                tmp.delete();
            }
        } catch (IOException | RuntimeException ignored) {
            tmp.delete();
        }
    }

    static JSONObject loadPageCache(java.io.File cacheRoot, String key) {
        java.io.File target = pageCacheFile(cacheRoot, key);
        if (target == null || !target.isFile() || target.length() > MAX_PAGE_CACHE_BYTES) return null;
        try {
            byte[] bytes = java.nio.file.Files.readAllBytes(target.toPath());
            return new JSONObject(new String(bytes, StandardCharsets.UTF_8));
        } catch (IOException | JSONException | RuntimeException invalid) {
            return null;
        }
    }

    /** Total number of indexed nodes currently in this graph projection. */
    int nodeCount() {
        return nodes.size();
    }

    /** True when a node with the given canonical {@code key} is indexed. */
    boolean hasNode(String key) {
        return key != null && nodes.containsKey(key);
    }

    /** Ordered list of indexed nodes whose {@code kind} equals the requested value. */
    List<Node> nodesByKind(String kind) {
        List<Node> matches = new ArrayList<>();
        if (kind == null) return matches;
        for (Node n : nodes.values()) {
            if (kind.equals(n.kind)) matches.add(n);
        }
        return matches;
    }

    /** Count of indexed nodes whose remote page or pack contents have been loaded. */
    int loadedCount() {
        int count = 0;
        for (Node n : nodes.values()) {
            if (n.loaded) count++;
        }
        return count;
    }

    /** True when {@code id} matches the canonical {@code content/raw-blake3-256.<64hex>} format. */
    static boolean isValidGraphId(String id) {
        return id != null && ID.matcher(id).matches();
    }

    /** True when {@code name} is a valid public room slug. */
    static boolean isValidRoomName(String name) {
        return name != null && ROOM.matcher(name).matches();
    }
}
