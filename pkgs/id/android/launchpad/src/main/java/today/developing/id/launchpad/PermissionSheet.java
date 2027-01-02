package today.developing.id.launchpad;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.Date;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Dialog values for the private admitted player. No wallet or signing operations. */
final class PermissionSheet {
    static final int MAX_WIRE = 262144;
    static final String PROTOCOL = "id.permissions/v1";
    final String id;
    final long expires;
    final boolean standing;
    final List<String> launch, later;
    final List<Ask> asks = new ArrayList<>();
    private final Map<String, Currency> currencies = new HashMap<>();

    /** An otherwise valid packet can expire in transit. Deny only its own ID. */
    static final class Expired extends JSONException {
        final String id;
        Expired(String id) {
            super("Permission request expired");
            this.id = id;
        }
    }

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
        if ("terminal.sandboxed".equals(key)) return "Use sandboxed terminal commands";
        if ("terminal.direct".equals(key)) {
            return "Direct terminal access (chat, forums, notifications, commands)";
        }
        require(key.matches("content/raw-blake3-256\\.[a-f0-9]{64}"));
        return "Read graph object " + key;
    }

    static String terminalWarning(String key) {
        if ("terminal.direct".equals(key)) {
            return "Warning: Direct terminal access lets this app invoke Uber terminal commands, "
                    + "including chat, forums, notifications, activity, and settings on your behalf. "
                    + "It is optional and only enabled after you opt in under Settings and approve "
                    + "this Launchpad prompt.";
        }
        if ("terminal.sandboxed".equals(key)) {
            return "Sandboxed terminal access is limited to this app's local commands and output. "
                    + "It cannot access your chat, forums, notifications, or account settings.";
        }
        return "";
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

    // Wire amounts are unsigned 128-bit integers in canonical decimal.
    // Neither floating point nor the smaller max-use bound applies.
    private static BigInteger amount(String raw) throws JSONException {
        require(raw != null && raw.matches("[1-9][0-9]{0,38}"));
        BigInteger value = new BigInteger(raw);
        require(value.bitLength() <= 128);
        return value;
    }

    static final class Currency {
        final String title, terms;
        final BigInteger per, total;
        final long expires;

        Currency(String key, JSONObject scope) throws JSONException {
            String op = text(scope, "op", 32), unit = text(scope, "currency", 128);
            boolean charge = "currency.charge".equals(op);
            int fields = charge ? 9 : 6;
            if (charge && scope.has("purpose")) fields++;
            if (charge && scope.has("rateLimit")) fields += 2;
            require((charge || "currency.balance.read".equals(op)) && scope.length() == fields);
            require(unit.matches("[a-zA-Z0-9_.:-]+") && key.equals(op + "/" + unit));
            String app = text(scope, "app", 128), world = text(scope, "world", 128);
            for (String value : new String[]{app, world}) require(value.matches("content/raw-blake3-256\\.[a-f0-9]{64}"));
            JSONArray parts = scope.getJSONArray("path");
            StringBuilder path = new StringBuilder();
            for (int i = 0; i < parts.length(); i++) {
                Object part = parts.get(i);
                require(part instanceof String && ((String) part).matches("[a-zA-Z0-9_.:-]{1,128}")
                        && !".".equals(part) && !"..".equals(part));
                path.append('/').append(part);
                require(path.length() <= 257);
            }
            expires = count(scope, "expires", 8640000000000000L);
            title = (charge ? "Allow charges in " : "Read your balance in ") + unit;
            String permission;
            if (charge) {
                per = amount(text(scope, "per_tx", 39));
                total = amount(text(scope, "total", 39));
                require(per.compareTo(total) <= 0);
                String approval = text(scope, "approval", 39);
                if ("always".equals(approval)) permission = "Confirm each charge";
                else if ("standing".equals(approval)) permission = "No further confirmation";
                else {
                    require(amount(approval).compareTo(per) < 0);
                    permission = "Confirm above " + approval;
                }
                permission = "Minor units · " + per + " per charge · " + total + " in total · " + permission;
                if (scope.has("purpose")) {
                    String purpose = text(scope, "purpose", 128);
                    require(purpose.matches("[a-zA-Z0-9_.:-]+"));
                    permission += " · Only for " + purpose;
                }
                if (scope.has("rateLimit")) {
                    long limit = count(scope, "rateLimit", 9007199254740991L);
                    long window = count(scope, "rateWindowMs", 9007199254740991L);
                    permission += " · Charge limit " + limit + " per fixed " + window + " ms window from Unix epoch";
                }
            } else {
                per = total = null;
                permission = "Balance only. Cannot spend.";
            }
            terms = permission + "\nApp " + app + "\nWorld " + world + "\nPath " + (path.length() > 0 ? path : "/")
                    + "\nUntil " + new Date(expires);
        }

        JSONObject narrow(String maxCharge, String maxTotal) throws JSONException {
            BigInteger a = amount(maxCharge), b = amount(maxTotal);
            require(a.compareTo(per) <= 0 && b.compareTo(total) <= 0 && a.compareTo(b) <= 0);
            return new JSONObject().put("per_tx", maxCharge).put("total", maxTotal);
        }
    }

    private List<String> group(JSONArray rows) throws JSONException {
        require(rows.length() <= 256);
        List<String> result = new ArrayList<>();
        for (int i = 0; i < rows.length(); ++i) {
            JSONObject row = rows.getJSONObject(i);
            if (row.has("payment")) {
                String key = text(row, "key", 160);
                Currency bound = new Currency(key, row.getJSONObject("payment"));
                require(row.length() == 2 && currencies.put(key, bound) == null);
                result.add(bound.title + " · " + bound.terms);
            } else {
                String limit = text(row, "limit", 1024);
                result.add(label(row) + (limit.isEmpty() ? "" : " · " + limit));
            }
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
        long earliest = Long.MAX_VALUE;
        for (int i = 0; i < requests.length(); ++i) {
            Ask ask = new Ask(requests.getJSONObject(i));
            asks.add(ask);
            earliest = Math.min(earliest, ask.expires);
        }
        expires = earliest;
        if (expired(now)) throw new Expired(id);
    }

    boolean expired(long now) { return now >= expires; }

    boolean requestsDirectTerminal() {
        for (Ask ask : asks) {
            if ("terminal.direct".equals(ask.key)) return true;
        }
        return false;
    }

    final class Ask {
        final String key, title, reason, context;
        final boolean warning;
        final Currency currency;
        final long maxUses, expires;

        Ask(JSONObject row) throws JSONException {
            key = text(row, "key", 160);
            currency = currencies.get(key);
            title = currency == null ? label(row) : currency.title;
            reason = text(row, "reason", 512);
            context = text(row, "context", 512);
            warning = flag(row, "warning");
            maxUses = count(row, "maxUses", 9007199254740991L);
            expires = count(row, "expires", 8640000000000000L);
            require(currency == null || expires <= currency.expires);
        }

        JSONObject answer(String action, String limit, String seconds, long now) throws JSONException {
            return answer(action, limit, seconds, now, null, null);
        }

        JSONObject answer(String action, String limit, String seconds, long now, String per, String total)
                throws JSONException {
            JSONObject result = new JSONObject().put("action", action);
            if ("deny".equals(action) || "never".equals(action)) return result;
            require("once".equals(action) || "session".equals(action) || (standing && "standing".equals(action)));
            if (currency != null && currency.per != null) result.put("caps", currency.narrow(per, total));
            else require(per == null && total == null);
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
