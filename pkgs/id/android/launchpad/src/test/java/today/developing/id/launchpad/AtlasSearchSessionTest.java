package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.reflect.Field;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.cert.Certificate;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;

import javax.net.ssl.HttpsURLConnection;

import static org.junit.Assert.*;

public class AtlasSearchSessionTest {
    private static final String USER = "u-" + "a".repeat(64);
    private static final String OTHER = "u-" + "b".repeat(64);
    private static final String SESSION = "1".repeat(64);
    private static final String NEXT = "2".repeat(64);

    private static String reply(String user, boolean empty) throws Exception {
        JSONArray results = new JSONArray();
        if (!empty) results.put(new JSONObject().put("title", "My entry").put("snippet", "A private match"));
        return new JSONObject().put("launchpadUser", user).put("groups", new JSONArray()
                .put(new JSONObject().put("source", "atlas-live").put("status", "ok")
                        .put("results", results))).toString();
    }

    /** In-memory response. No WebView, network or account is involved. */
    private static final class Exchange extends HttpsURLConnection {
        final Map<String, String> headers = new HashMap<>();
        final ByteArrayOutputStream sent = new ByteArrayOutputStream();
        final int status;
        final String response;
        int opens;
        boolean closed;

        Exchange(int status, String response) throws Exception {
            super(new URL(Catalog.ORIGIN + "/try/store/api/atlas"));
            this.status = status;
            this.response = response;
        }

        @Override public void connect() { fail("unexpected network"); }
        @Override public boolean usingProxy() { return false; }
        @Override public String getCipherSuite() { return null; }
        @Override public Certificate[] getLocalCertificates() { return null; }
        @Override public Certificate[] getServerCertificates() { return null; }
        @Override public void setRequestProperty(String name, String value) { headers.put(name, value); }
        @Override public OutputStream getOutputStream() { return sent; }
        @Override public int getResponseCode() { return status; }
        @Override public InputStream getInputStream() {
            assertEquals(200, status);
            return new ByteArrayInputStream(response.getBytes(StandardCharsets.UTF_8));
        }
        @Override public void disconnect() { closed = true; }

        HttpsURLConnection open(URL endpoint) {
            assertEquals(url.toString(), endpoint.toString());
            assertEquals(1, ++opens);
            return this;
        }

        AtlasSearch.Outcome run(Function<String, AppSession> verify) {
            return AtlasSearch.search("  notes  ", USER, true, () -> SESSION, verify, this::open);
        }
    }

    @Test public void onlyTheFixedStoreReceivesTheSessionAndChecksTheExpectedIdentity() throws Exception {
        Exchange exchange = new Exchange(200, reply(USER, false));
        AtlasSearch.Outcome answer = exchange.run(value -> {
            assertTrue(exchange.closed);
            assertEquals(SESSION, value);
            return AppSession.signedInForUserId(USER);
        });
        assertEquals(AtlasSearchScreen.State.RESULTS, AtlasSearchScreen.afterSearch(answer));
        assertEquals("My entry", answer.results.get(0).title);
        assertEquals("POST", exchange.getRequestMethod());
        assertFalse(exchange.getInstanceFollowRedirects());
        assertFalse(exchange.getUseCaches());
        assertEquals(4, exchange.headers.size());
        assertEquals(Catalog.ORIGIN, exchange.headers.get("Origin"));
        assertEquals("application/json", exchange.headers.get("Content-Type"));
        assertEquals("application/vnd.launchpad.atlas+json", exchange.headers.get("Accept"));
        assertEquals(AppSession.cookieHeader(SESSION), exchange.headers.get("Cookie"));
        JSONObject body = new JSONObject(exchange.sent.toString("UTF-8"));
        assertEquals(3, body.length());
        assertEquals("notes", body.getString("query"));
        assertEquals(USER, body.getString("launchpad_user"));
        assertEquals(AtlasSearch.PER_SOURCE, body.getInt("perSource"));
        for (Field field : BuildConfig.class.getDeclaredFields()) {
            if (field.getName().startsWith("ATLAS_")) {
                assertEquals("ATLAS_SEARCH_ENABLED", field.getName());
                assertEquals(boolean.class, field.getType());
            }
        }
    }

    @Test public void disabledAndSignedOutClientsNeverStartARequest() {
        AtlasSearch.Connection unreachable = url -> { throw new AssertionError("unexpected request"); };
        AtlasSearch.Outcome disabled = AtlasSearch.search("notes", USER, false,
                () -> { throw new AssertionError("unexpected sign-in lookup"); }, null, unreachable);
        assertTrue(disabled.error.contains("not configured"));
        for (String value : new String[]{null, "", "invalid"}) {
            AtlasSearch.Outcome missing = AtlasSearch.search("notes", USER, true, () -> value, null, unreachable);
            assertEquals(AtlasSearchScreen.State.SIGNED_OUT, AtlasSearchScreen.afterSearch(missing));
        }
    }

    @Test public void failedProfileLookupsSettleAndWithholdResultsUntilRetried() throws Exception {
        Function<String, AppSession> unavailable = value -> { throw new IllegalStateException(); };
        Function<String, AppSession> unverified = value -> AppSession.UNVERIFIED;
        for (Function<String, AppSession> profile : java.util.List.of(unavailable, unverified)) {
            AppSession account = AtlasSearch.resolveProfile(SESSION, profile);
            assertEquals(AtlasSearchScreen.State.UNVERIFIED, AtlasSearchScreen.initial(true, account));
            AtlasSearch.Outcome opaque = new Exchange(200, reply(USER, false)).run(profile);
            assertNull(opaque.results);
            assertEquals(AtlasSearchScreen.State.UNVERIFIED, AtlasSearchScreen.afterSearch(opaque));
        }
        assertEquals(AtlasSearchScreen.State.READY, AtlasSearchScreen.initial(true,
                AtlasSearch.resolveProfile(SESSION, value -> AppSession.signedInForUserId(USER))));
    }

    @Test public void accountChangeAfterResponseOrBeforeRenderingDropsEveryResult() throws Exception {
        for (AppSession identity : new AppSession[]{AppSession.GUEST, AppSession.REVOKED,
                AppSession.signedInForUserId(OTHER)}) {
            Exchange exchange = new Exchange(200, reply(USER, false));
            AtlasSearch.Outcome stale = exchange.run(value -> identity);
            assertNull(stale.results);
            assertEquals(AtlasSearchScreen.State.SIGNED_OUT, AtlasSearchScreen.afterSearch(stale));
        }
        AtomicReference<String> current = new AtomicReference<>(SESSION);
        Exchange exchange = new Exchange(200, reply(USER, false));
        AtlasSearch.Outcome rotated = AtlasSearch.search("notes", USER, true, current::get, value -> {
            current.set(NEXT);
            return AppSession.signedInForUserId(USER);
        }, exchange::open);
        assertNull(rotated.results);
        AtlasSearch.Outcome delivered = new Exchange(200, reply(USER, false))
                .run(value -> AppSession.signedInForUserId(USER));
        assertSame(delivered, AtlasSearchScreen.forDisplay(delivered, SESSION, SESSION));
        assertNull(AtlasSearchScreen.forDisplay(delivered, SESSION, NEXT).results);
        assertNull(AtlasSearchScreen.forDisplay(delivered, SESSION, "").results);
    }

    @Test public void responseRequiresRealEchoAndRefusalsNeverRetryAtTheDoor() throws Exception {
        for (int code : new int[]{401, 403, 409, 503}) {
            Exchange exchange = new Exchange(code, "");
            AtlasSearch.Outcome result = exchange.run(null);
            assertEquals(code == 503 ? AtlasSearchScreen.State.FAILED : AtlasSearchScreen.State.SIGNED_OUT,
                    AtlasSearchScreen.afterSearch(result));
            assertTrue(exchange.closed);
            assertEquals(1, exchange.opens);
        }
        for (String body : new String[]{reply(OTHER, false), "{\"source\":\"atlas-live\",\"results\":[]}"})
            assertFalse(new Exchange(200, body).run(null).isOk());
        AtlasSearch.Outcome empty = new Exchange(200, reply(USER, true))
                .run(value -> AppSession.signedInForUserId(USER));
        assertEquals(AtlasSearchScreen.State.EMPTY, AtlasSearchScreen.afterSearch(empty));
    }
}
