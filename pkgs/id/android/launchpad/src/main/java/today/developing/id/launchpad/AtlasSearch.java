package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import javax.net.ssl.HttpsURLConnection;

/**
 * Atlas search for the signed-in user (#30921): the Launchpad's
 * call path into the pm-search door's launchpad scope.
 *
 * The door (not this client) fans out to the atlas-search Worker,
 * and enforcement lives in the Atlas search path itself: a
 * Launchpad query may only return public GitHub data,
 * ID-graph-internal data, and the signed-in user's OWN data —
 * never another user's private content and never secret-tier
 * content. This client's job is narrower: state the signed-in
 * user's graph identity exactly once, under the door's
 * launchpad-scoped caller token, and refuse any answer that does
 * not echo the scope it ran under.
 *
 * Configuration rides BuildConfig (ATLAS_DOOR_URL /
 * ATLAS_DOOR_TOKEN, from the launchpadAtlasDoorUrl /
 * launchpadAtlasDoorToken Gradle properties at build time). An
 * unconfigured build reports not-configured and never calls out.
 * The token is the door's low-value app token for the
 * "launchpad:search" route — the same credential class as the PM
 * app's token, not a fleet credential.
 *
 * Synchronous, like AppSession.check: call off the UI thread.
 */
final class AtlasSearch {
    static final int MAX_RESPONSE_BYTES = 262144;
    static final int CONNECT_TIMEOUT_MS = 5000;
    // Atlas upstream latency is seconds-scale per source; the
    // door's own atlas timeout is 25 s, so the read window must
    // exceed it.
    static final int READ_TIMEOUT_MS = 30000;
    static final int PER_SOURCE = 8;

    private AtlasSearch() {}

    static boolean isConfigured() {
        return !BuildConfig.ATLAS_DOOR_URL.isEmpty() && !BuildConfig.ATLAS_DOOR_TOKEN.isEmpty();
    }

    /** One served result from the scoped Atlas group. */
    static final class Result {
        final String title;
        final String snippet;
        final String text;

        Result(String title, String snippet, String text) {
            this.title = title;
            this.snippet = snippet;
            this.text = text;
        }
    }

    /** A search outcome: results, or the reason none are served. */
    static final class Outcome {
        final List<Result> results;
        final String error;

        private Outcome(List<Result> results, String error) {
            this.results = results;
            this.error = error;
        }

        static Outcome ok(List<Result> results) {
            return new Outcome(results, null);
        }

        static Outcome fail(String error) {
            return new Outcome(null, error);
        }

        boolean isOk() {
            return error == null;
        }
    }

    /** The exact request body the door contract expects. */
    static String buildRequestJson(String query, String userId) throws Exception {
        JSONObject body = new JSONObject();
        body.put("query", query);
        body.put("launchpad_user", userId);
        body.put("perSource", PER_SOURCE);
        return body.toString();
    }

    /**
     * Parse a door answer for the scoped Atlas group. The answer
     * must echo the user it ran for and carry an ok atlas-live
     * group; anything else — a scope dropped on the way, a group
     * in error — is a failure, never a partial serve.
     */
    static Outcome parseResponse(String raw, String userId) {
        if (raw == null || raw.isEmpty() || raw.length() > MAX_RESPONSE_BYTES) {
            return Outcome.fail("empty or oversized response");
        }
        try {
            JSONObject body = new JSONObject(raw);
            if (!userId.equals(body.optString("launchpadUser", ""))) {
                return Outcome.fail("the answer does not state the scope it ran under");
            }
            JSONArray groups = body.optJSONArray("groups");
            if (groups == null) return Outcome.fail("the answer carries no groups");
            for (int i = 0; i < groups.length(); i++) {
                JSONObject group = groups.optJSONObject(i);
                if (group == null || !"atlas-live".equals(group.optString("source", ""))) continue;
                if (!"ok".equals(group.optString("status", ""))) {
                    return Outcome.fail("atlas search failed: " + group.optString("note", "unknown"));
                }
                List<Result> results = new ArrayList<>();
                JSONArray rows = group.optJSONArray("results");
                if (rows != null) {
                    for (int j = 0; j < rows.length(); j++) {
                        JSONObject row = rows.optJSONObject(j);
                        if (row == null) continue;
                        results.add(new Result(
                                row.optString("title", ""),
                                row.optString("snippet", ""),
                                row.optString("text", "")));
                    }
                }
                return Outcome.ok(results);
            }
            return Outcome.fail("the answer carries no atlas group");
        } catch (Exception invalid) {
            return Outcome.fail("unparseable response");
        }
    }

    /**
     * Run one scoped search for the signed-in user. `userId` is
     * the AppSession graph identity; anything that is not a
     * validated signed-in identity is refused before any call.
     */
    static Outcome search(String query, String userId) {
        if (!isConfigured()) return Outcome.fail("atlas search is not configured in this build");
        if (!AppSession.isValidUserId(userId)) return Outcome.fail("not signed in");
        if (query == null || query.trim().isEmpty()) return Outcome.fail("empty query");
        try {
            byte[] payload = buildRequestJson(query.trim(), userId).getBytes(StandardCharsets.UTF_8);
            HttpsURLConnection connection = (HttpsURLConnection)
                    new URL(BuildConfig.ATLAS_DOOR_URL + "/search").openConnection();
            try {
                connection.setInstanceFollowRedirects(false);
                connection.setUseCaches(false);
                connection.setConnectTimeout(CONNECT_TIMEOUT_MS);
                connection.setReadTimeout(READ_TIMEOUT_MS);
                connection.setRequestMethod("POST");
                connection.setRequestProperty("Authorization", "Bearer " + BuildConfig.ATLAS_DOOR_TOKEN);
                connection.setRequestProperty("Content-Type", "application/json");
                connection.setDoOutput(true);
                try (OutputStream out = connection.getOutputStream()) {
                    out.write(payload);
                }
                int status = connection.getResponseCode();
                if (status != 200) return Outcome.fail("search door answered " + status);
                try (InputStream input = connection.getInputStream()) {
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    byte[] buffer = new byte[4096];
                    for (int n; (n = input.read(buffer)) != -1;) {
                        if (bytes.size() + n > MAX_RESPONSE_BYTES) {
                            return Outcome.fail("oversized response");
                        }
                        bytes.write(buffer, 0, n);
                    }
                    return parseResponse(bytes.toString("UTF-8"), userId);
                }
            } finally {
                connection.disconnect();
            }
        } catch (Exception unavailable) {
            return Outcome.fail("search unavailable: " + unavailable.getClass().getSimpleName());
        }
    }
}
