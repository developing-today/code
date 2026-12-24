package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class GoogleExchange2223zTest {
    private static final String HEX = "0123456789abcdef".repeat(4);
    private static final String COOKIE = "__Host-launchpad=" + HEX
            + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

    @Test public void sessionExtractsExactHostCookieAcrossHeaderPositions() {
        assertEquals(HEX, GoogleExchange.session("__Host-launchpad=" + HEX));
        assertEquals(HEX, GoogleExchange.session("a=1;__Host-launchpad=" + HEX + "; b=2"));
        assertEquals(HEX, GoogleExchange.session("a=1;   __Host-launchpad=" + HEX + "; b=2"));
        assertEquals(HEX, GoogleExchange.session("a=1; __Host-launchpad=" + HEX));

        assertEquals("", GoogleExchange.session(""));
        assertEquals("", GoogleExchange.session("not__Host-launchpad=" + HEX));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + HEX.toUpperCase()));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + HEX.substring(0, 63)));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + HEX + "a"));
    }

    @Test public void challengeRejectsMalformedHexAndMissingFields() throws Exception {
        JSONObject validOpts = new JSONObject()
                .put("androidReady", true)
                .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                .put("nonce", HEX);
        JSONObject valid = new JSONObject().put("ticket", HEX).put("options", validOpts);
        GoogleExchange.Challenge parsed = new GoogleExchange.Challenge(valid);
        assertEquals(HEX, parsed.ticket);
        assertEquals(HEX, parsed.nonce);

        // Missing required keys
        assertThrows(JSONException.class,
                () -> new GoogleExchange.Challenge(new JSONObject().put("options", validOpts)));
        assertThrows(JSONException.class,
                () -> new GoogleExchange.Challenge(new JSONObject().put("ticket", HEX)));

        // Uppercase or wrong-length ticket / nonce
        for (String badHex : new String[]{HEX.toUpperCase(), HEX.substring(0, 63), HEX + "0"}) {
            JSONObject badTicket = new JSONObject().put("ticket", badHex).put("options", validOpts);
            assertThrows(JSONException.class, () -> new GoogleExchange.Challenge(badTicket));

            JSONObject badNonceOpts = new JSONObject()
                    .put("androidReady", true)
                    .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                    .put("nonce", badHex);
            JSONObject badNonce = new JSONObject().put("ticket", HEX).put("options", badNonceOpts);
            assertThrows(JSONException.class, () -> new GoogleExchange.Challenge(badNonce));
        }
    }

    @Test public void loginEnforcesStrictUserIdAndCookieAttributes() throws Exception {
        JSONObject body = new JSONObject().put("id", "u-" + HEX);
        GoogleExchange.Login login = new GoogleExchange.Login(body, COOKIE);
        assertEquals("u-" + HEX, login.id);
        assertEquals(COOKIE, login.cookie);

        for (String badId : new String[]{HEX, "u-" + HEX.toUpperCase(), "u-" + HEX.substring(0, 63), "u-" + HEX + "f"}) {
            assertThrows(JSONException.class,
                    () -> new GoogleExchange.Login(new JSONObject().put("id", badId), COOKIE));
        }
        for (String badCookie : new String[]{
                COOKIE.replace("Path=/; ", ""),
                COOKIE.replace("Max-Age=604800", "Max-Age=3600"),
                COOKIE + ";",
                COOKIE.replace(HEX, HEX.toUpperCase())
        }) {
            assertThrows(JSONException.class, () -> new GoogleExchange.Login(body, badCookie));
        }
    }

    @Test public void finishRejectsInvalidTokensBeforeNetworkCall() throws Exception {
        JSONObject validOpts = new JSONObject()
                .put("androidReady", true)
                .put("clientId", GoogleExchange.WEB_CLIENT_ID)
                .put("nonce", HEX);
        GoogleExchange.Challenge challenge = new GoogleExchange.Challenge(
                new JSONObject().put("ticket", HEX).put("options", validOpts));

        assertThrows(JSONException.class, () -> GoogleExchange.finish(challenge, null));
        assertThrows(JSONException.class, () -> GoogleExchange.finish(challenge, ""));
        assertThrows(JSONException.class, () -> GoogleExchange.finish(challenge, "t".repeat(16385)));
    }

    @Test public void messageForAndRejectedNeedsPairingCoverAllCodes() {
        assertEquals(GoogleExchange.messageFor("google_nonce"), GoogleExchange.messageFor("google_time"));
        assertTrue(new GoogleExchange.Rejected("google_client").needsPairing);
        for (String code : new String[]{"google_keys", "google_time", "google_nonce", "unknown", "", null}) {
            GoogleExchange.Rejected rej = new GoogleExchange.Rejected(code);
            assertFalse("Unexpected needsPairing for " + code, rej.needsPairing);
            assertNotNull(rej.getMessage());
            assertFalse(rej.getMessage().isEmpty());
        }
    }
}
