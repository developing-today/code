package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

public final class HostedLinks1736zTest {
    @Test public void compactShareAndRetryPredicatesMatchCanonicalGuards() {
        assertTrue(HostedLinks.isCompactId("id:app/super"));
        assertFalse(HostedLinks.isCompactId("id:app/super?token=secret"));
        assertFalse(HostedLinks.isCompactId(null));

        assertTrue(HostedLinks.isShareable(Catalog.STORE));
        assertFalse(HostedLinks.isShareable("https://example.com/try/store/"));

        assertTrue(HostedLinks.isSafeRetryUrl(Catalog.STORE));
        assertFalse(HostedLinks.isSafeRetryUrl(Catalog.STORE + "?redirect=https://evil.example/"));
        assertFalse(HostedLinks.isSafeRetryUrl("https://example.com/"));
    }

    @Test public void irohRelayPingUrlBuildsOnlyAllowlistedPingEndpoints() {
        for (String host : HostedLinks.irohRelayPingHosts()) {
            String pingUrl = HostedLinks.irohRelayPingUrl(host);
            assertEquals("https://" + host + "/ping", pingUrl);
            assertTrue(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl));
        }
        assertNull(HostedLinks.irohRelayPingUrl(null));
        assertNull(HostedLinks.irohRelayPingUrl("evil.example"));
        assertNull(HostedLinks.irohRelayPingUrl("use1-1.relay.n0.iroh.link:443"));
    }
}
