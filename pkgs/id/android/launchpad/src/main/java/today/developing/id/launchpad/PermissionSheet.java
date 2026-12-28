package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Dialog values for the private admitted player. No wallet or signing operations. */
final class PermissionSheet {
    static final int MAX_WIRE = 262144;
    static final String PROTOCOL = "id.permissions/v1";
    final String id;
    final boolean standing;
    final List<String> launch, later;
    final List<Ask> asks = new ArrayList<>();

    static void require(boolean ok) throws JSONException {
        if (!ok) throw new JSONException("Invalid permission request");
    }

    private static String text(JSONObject row, String field, int limit) throws JSONException {
        Object value = row.get(field);
        require(value instanceof String && ((String) value).length() <= limit);
        String plain = (String) value;
        require(!plain.matches("(?s).*[\\p{Cc}\\p{Cf}\\p{Zl}\\p{Zp}].*"));
        return plain;
    }

    static String label(JSONObject row) throws JSONException {
        String key = text(row, "key", 128);
        if ("time.tick".equals(key)) return "Receive clock ticks";
        require(key.matches("content/raw-blake3-256\\.[a-f0-9]{64}"));
        return "Read graph object " + key;
    }

    private static long count(JSONObject row, String field, long max) throws JSONException {
        Object value = row.get(field);
        require(value instanceof Long || value instanceof Integer);
        long n = ((Number) value).longValue();
        require(n > 0 && n <= max);
        return n;
    }

    private static boolean flag(JSONObject row, String field) throws JSONException {
        Object value = row.get(field);
        require(value instanceof Boolean);
        return (Boolean) value;
    }

    private static List<String> group(JSONArray rows) throws JSONException {
        require(rows.length() <= 256);
        List<String> result = new ArrayList<>();
        for (int i = 0; i < rows.length(); ++i) {
            JSONObject row = rows.getJSONObject(i);
            String limit = text(row, "limit", 1024);
            result.add(label(row) + (limit.isEmpty() ? "" : " · " + limit));
        }
        return result;
    }

    PermissionSheet(String raw, String app, String publisher, String build, long now) throws JSONException {
        require(raw != null && raw.length() <= MAX_WIRE);
        JSONObject model = new JSONObject(raw);
        id = text(model, "id", 36);
        require(id.matches("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}") &&
                app.equals(text(model, "app", 128)) && publisher.equals(text(model, "publisher", 128)) &&
                build.equals(text(model, "buildSha256", 64)));
        standing = flag(model, "allowStanding");
        launch = group(model.getJSONArray("launch"));
        later = group(model.getJSONArray("later"));
        JSONArray requests = model.getJSONArray("requests");
        require(requests.length() > 0 && requests.length() <= 32);
        for (int i = 0; i < requests.length(); ++i) asks.add(new Ask(requests.getJSONObject(i), now));
    }

    final class Ask {
        final String title, reason, context;
        final boolean warning;
        final long maxUses, expires;

        Ask(JSONObject row, long now) throws JSONException {
            title = label(row);
            reason = text(row, "reason", 512);
            context = text(row, "context", 512);
            warning = flag(row, "warning");
            maxUses = count(row, "maxUses", 9007199254740991L);
            expires = count(row, "expires", 8640000000000000L);
            require(expires > now);
        }

        JSONObject answer(String action, String limit, String seconds, long now) throws JSONException {
            JSONObject result = new JSONObject().put("action", action);
            if ("deny".equals(action) || "never".equals(action)) return result;
            require("once".equals(action) || "session".equals(action) || (standing && "standing".equals(action)));
            long uses = "once".equals(action) ? 1 : number(limit);
            require(uses <= maxUses && now < expires);
            long until = expires;
            if (!seconds.isEmpty()) {
                long duration = number(seconds);
                if (duration <= (expires - now) / 1000) until = now + duration * 1000;
            }
            return result.put("maxUses", uses).put("expires", until);
        }

        private long number(String value) throws JSONException {
            require(value != null && value.matches("[1-9][0-9]{0,15}"));
            return Long.parseLong(value);
        }
    }
}
