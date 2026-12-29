package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

public final class GoogleExchange0120zTest {
    private static final String HEX64_A =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String HEX64_B =
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    private static final String VALID_UID = "u-" + HEX64_A;
    private static final String VALID_COOKIE =
            "__Host-launchpad=" + HEX64_B + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

    @Test
    public void tokenCookieAndRetryableErrorClassification() {
        assertEquals(HEX64_A, GoogleExchange.session("foo=1; __Host-launchpad=" + HEX64_A + "; bar=2"));
        assertEquals("", GoogleExchange.session("foo=1; bar=2"));
        assertEquals("", GoogleExchange.session(null));

        assertTrue(GoogleExchange.isValidHexToken(HEX64_A));
        assertFalse(GoogleExchange.isValidHexToken(HEX64_A.toUpperCase()));
        assertTrue(GoogleExchange.isValidUserId(VALID_UID));
        assertFalse(GoogleExchange.isValidUserId("u-123"));
        assertTrue(GoogleExchange.isValidSessionCookie(VALID_COOKIE));
        assertFalse(GoogleExchange.isValidSessionCookie("__Host-launchpad=" + HEX64_B + "; Path=/"));

        assertTrue(GoogleExchange.isRetryableError("google_keys"));
        assertTrue(GoogleExchange.isRetryableError("google_time"));
        assertTrue(GoogleExchange.isRetryableError("google_nonce"));
        assertFalse(GoogleExchange.isRetryableError("google_client"));
        assertFalse(GoogleExchange.isRetryableError(null));

        GoogleExchange.Rejected pairing = new GoogleExchange.Rejected("google_client");
        assertTrue(pairing.needsPairing);
        assertTrue(pairing.getMessage().contains("browser"));
        GoogleExchange.Rejected retryable = new GoogleExchange.Rejected("google_keys");
        assertFalse(retryable.needsPairing);
    }

    @Test
    public void challengeValidatesClientIdReadinessAndHexFields() throws Exception {
        JSONObject ok = new JSONObject()
                .put("ticket", HEX64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", HEX64_B));
        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(ok);
        assertEquals(HEX64_A, challenge.ticket);
        assertEquals(HEX64_B, challenge.nonce);

        // Wrong client ID raises Rejected(needsPairing=true).
        JSONObject wrongClient = new JSONObject()
                .put("ticket", HEX64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", "wrong.apps.googleusercontent.com")
                        .put("nonce", HEX64_B));
        try {
            new GoogleExchange.Challenge(wrongClient);
            fail("Expected GoogleExchange.Rejected for wrong clientId");
        } catch (GoogleExchange.Rejected expected) {
            assertTrue(expected.needsPairing);
        }

        // Non-hex nonce raises JSONException.
        JSONObject badNonce = new JSONObject()
                .put("ticket", HEX64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", "not-64-hex"));
        try {
            new GoogleExchange.Challenge(badNonce);
            fail("Expected JSONException for bad nonce");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }
    }

    @Test
    public void loginAndFinishRejectMalformedInputsLocally() throws Exception {
        GoogleExchange.Login login = new GoogleExchange.Login(
                new JSONObject().put("id", VALID_UID), VALID_COOKIE);
        assertEquals(VALID_UID, login.id);
        assertEquals(VALID_COOKIE, login.cookie);

        try {
            new GoogleExchange.Login(new JSONObject().put("id", VALID_UID), "bad-cookie");
            fail("Expected JSONException for malformed Set-Cookie");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().contains("Invalid"));
        }

        JSONObject ok = new JSONObject()
                .put("ticket", HEX64_A)
                .put("options", new JSONObject()
                        .put("androidReady", true)
                        .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                        .put("nonce", HEX64_B));
        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(ok);

        try {
            GoogleExchange.finish(challenge, "");
            fail("Expected JSONException for empty token");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().contains("Invalid token"));
        }

        StringBuilder tooLong = new StringBuilder(GoogleExchange.MAX_TOKEN_LENGTH + 1);
        for (int i = 0; i <= GoogleExchange.MAX_TOKEN_LENGTH; i++) {
            tooLong.append('a');
        }
        try {
            GoogleExchange.finish(challenge, tooLong.toString());
            fail("Expected JSONException for oversized token");
        } catch (JSONException expected) {
            assertTrue(expected.getMessage().contains("Invalid token"));
        }
    }
}
