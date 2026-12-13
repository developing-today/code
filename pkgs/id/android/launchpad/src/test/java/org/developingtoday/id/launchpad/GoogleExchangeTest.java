package org.developingtoday.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class GoogleExchangeTest {
    private static final String HEX = "abcdef0123456789".repeat(4);
    private static final String COOKIE = "__Host-launchpad=" + HEX
            + "; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800";

    @Test public void onlyAnExplicitStoreTapCanStartThePicker() {
        String to = Catalog.STORE + "?native-google=1";
        assertTrue(HostedLinks.google(Catalog.STORE + "?id=irc", to, true));
        assertFalse(HostedLinks.google(Catalog.STORE, to, false));
        assertFalse(HostedLinks.google(Catalog.STORE, to + "&redirect=other", true));
        assertFalse(HostedLinks.google(Catalog.STORE + "?android=" + HEX, to, true));
        assertFalse(HostedLinks.google(Catalog.ORIGIN + "/try/player/", to, true));
        assertFalse(HostedLinks.google("https://other.test/try/store/", to, true));
        assertFalse(HostedLinks.google(null, to, true));
        assertEquals(Catalog.STORE, HostedLinks.share(to));
    }

    @Test public void bindCredentialToTheFreshWebChallenge() throws Exception {
        JSONObject options = new JSONObject().put("clientId", "123-demo.apps.googleusercontent.com").put("nonce", HEX);
        JSONObject body = new JSONObject().put("ticket", HEX).put("options", options);
        GoogleExchange.Challenge request = new GoogleExchange.Challenge(body);
        assertEquals(HEX, request.nonce);
        options.put("nonce", "");
        assertThrows(JSONException.class, () -> new GoogleExchange.Challenge(body));
        options.put("nonce", HEX).put("clientId", "123-demo.apps.googleusercontent.com.test");
        assertThrows(JSONException.class, () -> new GoogleExchange.Challenge(body));
    }

    @Test public void providerErrorsAreSafeAndActionable() {
        assertTrue(GoogleExchange.messageFor("google_client").contains("browser"));
        assertTrue(GoogleExchange.messageFor("google_nonce").contains("fresh"));
        assertTrue(GoogleExchange.messageFor("google_keys").contains("minute"));
        assertFalse(GoogleExchange.messageFor("sensitive-data").contains("sensitive-data"));
    }

    @Test public void onlyInstallAnExactHostSession() throws Exception {
        JSONObject body = new JSONObject().put("id", "u-" + HEX);
        assertEquals(COOKIE, new GoogleExchange.Login(body, COOKIE).cookie);
        assertEquals(HEX, GoogleExchange.session("unrelated=1; " + COOKIE));
        assertEquals("", GoogleExchange.session(null));
        assertEquals("", GoogleExchange.session("x" + COOKIE));
        assertEquals("", GoogleExchange.session("__Host-launchpad=" + HEX + "0"));
        for (String bad : new String[]{null, "", COOKIE.replace(" HttpOnly;", ""),
                COOKIE.replace("SameSite=Strict", "SameSite=None"), COOKIE + "; Domain=.example.org",
                COOKIE.replace(" Secure;", ""), COOKIE.replace(HEX, "0000")}) {
            assertThrows(JSONException.class, () -> new GoogleExchange.Login(body, bad));
        }
        body.put("id", "");
        assertThrows(JSONException.class, () -> new GoogleExchange.Login(body, COOKIE));
    }
}
