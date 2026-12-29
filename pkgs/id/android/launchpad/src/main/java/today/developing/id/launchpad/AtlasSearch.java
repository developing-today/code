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
import java.util.function.Function;
import java.util.function.Supplier;

import javax.net.ssl.HttpsURLConnection;

/**
 * Signed-in Atlas search (#30921, #31062). Only the existing Launchpad
 * origin receives a session. The Store proxy derives the graph identity
 * from that session, checks the search door's scope, and returns the
 * verified scope with sanitized results. Run off the UI thread.
 */
final class AtlasSearch {
    static final int MAX_RESPONSE_BYTES = 262144;
    static final int CONNECT_TIMEOUT_MS = 5000;
    // Atlas upstream latency is seconds-scale per source; the
    // door's own atlas timeout is 25 s, so the read window must
    // exceed it.
    static final int READ_TIMEOUT_MS = 30000;
    static final int PER_SOURCE = 8;
    static final String PATH = "/try/store/api/atlas";
    static final String ACCEPT = "application/vnd.launchpad.atlas+json";

    private AtlasSearch() {}

    static boolean isConfigured() {
        return BuildConfig.ATLAS_SEARCH_ENABLED;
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
        enum Failure { SIGNED_OUT, UNVERIFIED, ERROR }
        final Failure failure;

        private Outcome(List<Result> results, String error, Failure failure) {
            this.results = results;
            this.error = error;
            this.failure = failure;
        }

        static Outcome signedOut() {
            return new Outcome(null, "not signed in", Failure.SIGNED_OUT);
        }

        static Outcome unverified() {
            return new Outcome(null, "sign-in could not be verified", Failure.UNVERIFIED);
        }

        static Outcome ok(List<Result> results) {
            return new Outcome(results, null, null);
        }

        static Outcome fail(String error) {
            return new Outcome(null, error, Failure.ERROR);
        }

        boolean isOk() {
            return error == null;
        }
    }

    /** The ID is a precondition. A different authenticated actor must
     * never run this search, even if the account changed before the POST. */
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
                if (rows == null) return Outcome.fail("the answer carries no results array");
                for (int j = 0; j < rows.length(); j++) {
                    JSONObject row = rows.optJSONObject(j);
                    if (row == null) continue;
                    results.add(new Result(
                            row.optString("title", ""),
                            row.optString("snippet", ""),
                            row.optString("text", "")));
                }
                return Outcome.ok(results);
            }
            return Outcome.fail("the answer carries no atlas group");
        } catch (Exception invalid) {
            return Outcome.fail("unparseable response");
        }
    }

    interface Connection {
        HttpsURLConnection open(URL endpoint) throws Exception;
    }

    /** A completed lookup must leave the UI in a settled, retryable state. */
    static AppSession resolveProfile(String session, Function<String, AppSession> profile) {
        if (!AppSession.isValidSessionToken(session)) return AppSession.GUEST;
        try {
            AppSession account = profile.apply(session);
            return account != null && account.isSettled() ? account : AppSession.UNVERIFIED;
        } catch (RuntimeException unavailable) {
            return AppSession.UNVERIFIED;
        }
    }

    static Outcome search(String query, String userId) {
        return search(query, userId, isConfigured(), GoogleSignIn::session, AppSession::check,
                url -> (HttpsURLConnection) url.openConnection());
    }

    static Outcome search(String query, String userId, boolean enabled, Supplier<String> current,
                          Function<String, AppSession> profile, Connection connectionFactory) {
        if (!enabled) return Outcome.fail("atlas search is not configured in this build");
        if (!AppSession.isValidUserId(userId)) return Outcome.signedOut();
        if (query == null || query.trim().isEmpty()) return Outcome.fail("empty query");
        try {
            String session = current.get();
            String cookie = AppSession.cookieHeader(session);
            if (cookie == null) return Outcome.signedOut();
            byte[] payload = buildRequestJson(query.trim(), userId).getBytes(StandardCharsets.UTF_8);
            HttpsURLConnection connection = connectionFactory.open(new URL(Catalog.ORIGIN + PATH));
            Outcome answer;
            try {
                connection.setInstanceFollowRedirects(false);
                connection.setUseCaches(false);
                connection.setConnectTimeout(CONNECT_TIMEOUT_MS);
                connection.setReadTimeout(READ_TIMEOUT_MS);
                connection.setRequestMethod("POST");
                connection.setRequestProperty("Origin", Catalog.ORIGIN);
                connection.setRequestProperty("Accept", ACCEPT);
                connection.setRequestProperty("Cookie", cookie);
                connection.setRequestProperty("Content-Type", "application/json");
                connection.setDoOutput(true);
                try (OutputStream out = connection.getOutputStream()) {
                    out.write(payload);
                }
                int status = connection.getResponseCode();
                if (status == 401 || status == 403 || status == 409) return Outcome.signedOut();
                if (status != 200) return Outcome.fail("search service answered " + status);
                try (InputStream input = connection.getInputStream()) {
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    byte[] buffer = new byte[4096];
                    for (int n; (n = input.read(buffer)) != -1;) {
                        if (bytes.size() + n > MAX_RESPONSE_BYTES) {
                            return Outcome.fail("oversized response");
                        }
                        bytes.write(buffer, 0, n);
                    }
                    answer = parseResponse(bytes.toString("UTF-8"), userId);
                }
            } finally {
                connection.disconnect();
            }
            // The session can expire or change while Atlas is answering.
            // Recheck against the authoritative profile before delivery.
            if (!session.equals(current.get())) return Outcome.signedOut();
            if (!answer.isOk()) return answer;
            AppSession confirmed = resolveProfile(session, profile);
            if (!session.equals(current.get())) return Outcome.signedOut();
            if (confirmed.isUnverified()) return Outcome.unverified();
            if (!userId.equals(confirmed.userId())) return Outcome.signedOut();
            return answer;
        } catch (Exception unavailable) {
            return Outcome.fail("search unavailable: " + unavailable.getClass().getSimpleName());
        }
    }
}
