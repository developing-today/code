package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

public final class GoogleExchange1645zTest {

    private static String hex64(char ch) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) sb.append(ch);
        return sb.toString();
    }

    @Test
    public void sessionExtractorAndTokenValidatorsEnforceStrictFormats() {
        String token = hex64('a');
        String cookie = "__Host-launchpad=" + token + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

        assertEquals(token, GoogleExchange.session("__Host-launchpad=" + token));
        assertEquals(token, GoogleExchange.session("theme=dark; __Host-launchpad=" + token + "; other=1"));
        assertEquals("", GoogleExchange.session(null));
        assertEquals("", GoogleExchange.session(""));
        assertEquals("", GoogleExchange.session("__Host-launchpad=short"));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + hex64('A')));

        assertTrue(GoogleExchange.isValidHexToken(token));
        assertFalse(GoogleExchange.isValidHexToken(null));
        assertFalse(GoogleExchange.isValidHexToken(hex64('g')));

        assertTrue(GoogleExchange.isValidUserId("u-" + token));
        assertFalse(GoogleExchange.isValidUserId(token));
        assertFalse(GoogleExchange.isValidUserId(null));

        assertTrue(GoogleExchange.isValidSessionCookie(cookie));
        assertFalse(GoogleExchange.isValidSessionCookie("__Host-launchpad=" + token + "; Path=/"));
        assertFalse(GoogleExchange.isValidSessionCookie(null));
        assertEquals(16384, GoogleExchange.MAX_TOKEN_LENGTH);
        assertEquals(8192, GoogleExchange.MAX_REPLY_BYTES);
    }

    @Test
    public void challengeValidatesClientIdReadinessAndHexFields() throws Exception {
        String ticket = hex64('1');
        String nonce = hex64('2');
        JSONObject valid = new JSONObject()
                .put("ticket", ticket)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", nonce));

        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(valid);
        assertEquals(ticket, challenge.ticket);
        assertEquals(nonce, challenge.nonce);

        // Wrong clientId or androidReady=false throws Rejected with needsPairing=true.
        JSONObject notReady = new JSONObject()
                .put("ticket", ticket)
                .put("options", new JSONObject()
                        .put("androidReady", false)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", nonce));
        try {
            new GoogleExchange.Challenge(notReady);
            fail("Expected Rejected when androidReady is false");
        } catch (GoogleExchange.Rejected expected) {
            assertTrue(expected.needsPairing);
        }

        // Malformed hex ticket throws JSONException.
        JSONObject badTicket = new JSONObject()
                .put("ticket", "not-hex")
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", nonce));
        try {
            new GoogleExchange.Challenge(badTicket);
            fail("Expected JSONException for malformed ticket");
        } catch (JSONException expected) {
            // expected
        }
    }

    @Test
    public void loginValidatesUserIdAndExactSetCookieHeader() throws Exception {
        String hex = hex64('f');
        String userId = "u-" + hex;
        String cookie = "__Host-launchpad=" + hex + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

        GoogleExchange.Login login = new GoogleExchange.Login(new JSONObject().put("id", userId), cookie);
        assertEquals(userId, login.id);
        assertEquals(cookie, login.cookie);

        try {
            new GoogleExchange.Login(new JSONObject().put("id", "bad-id"), cookie);
            fail("Expected JSONException for invalid user id");
        } catch (JSONException expected) {
            // expected
        }

        try {
            new GoogleExchange.Login(new JSONObject().put("id", userId), "session=weak");
            fail("Expected JSONException for weak cookie header");
        } catch (JSONException expected) {
            // expected
        }
    }

    @Test
    public void errorMessagesRetryabilityAndFinishInputGuardsMatchContract() throws Exception {
        assertTrue(GoogleExchange.isRetryableError("google_keys"));
        assertTrue(GoogleExchange.isRetryableError("google_time"));
        assertTrue(GoogleExchange.isRetryableError("google_nonce"));
        assertFalse(GoogleExchange.isRetryableError("google_client"));
        assertFalse(GoogleExchange.isRetryableError("unknown"));
        assertFalse(GoogleExchange.isRetryableError(null));

        assertTrue(GoogleExchange.messageFor("google_client").contains("browser"));
        assertTrue(GoogleExchange.messageFor("google_keys").contains("temporarily unavailable"));
        assertTrue(GoogleExchange.messageFor("google_time").contains("out of date"));
        assertEquals(GoogleExchange.messageFor("google_time"), GoogleExchange.messageFor("google_nonce"));
        assertEquals(GoogleExchange.messageFor(null), GoogleExchange.messageFor("unexpected_code"));

        GoogleExchange.Rejected pairing = new GoogleExchange.Rejected("google_client");
        assertTrue(pairing.needsPairing);
        GoogleExchange.Rejected transientErr = new GoogleExchange.Rejected("google_keys");
        assertFalse(transientErr.needsPairing);

        // finish() rejects null challenge or empty/oversized tokens before opening any connection.
        try {
            GoogleExchange.finish(null, "tok");
            fail("Expected JSONException for null challenge");
        } catch (JSONException expected) {
            // expected
        }
    }
}
