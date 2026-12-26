package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure JVM host unit tests for {@link HostedLinks} deep-link safety, handoff classification, and relay pings (Refs #5199). */
public final class HostedLinks0442zTest {

    private static final String HEX_64 = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

    @Test
    public void compactIdCanonicalizationAndEmbeddedImageEnforceFailClosedRules() {
        String encoded = HostedLinks.compact("id:app/snake");
        assertNotNull(encoded);
        assertTrue(encoded.startsWith(Catalog.STORE + "#open="));
        assertTrue(HostedLinks.isCompactId("id:app/snake"));
        assertFalse(HostedLinks.isCompactId("id:app/snake?token=secret"));
        assertFalse(HostedLinks.isCompactId("id:app/snake?android=123"));
        assertFalse(HostedLinks.isCompactId("id:app//double-slash"));
        assertFalse(HostedLinks.isCompactId("https://example.com"));

        assertEquals(Catalog.STORE, HostedLinks.canonical(Catalog.ORIGIN + "/"));
        assertEquals(HostedLinks.PAGES, HostedLinks.canonical(Catalog.ORIGIN + "/try/pages"));
        assertEquals(HostedLinks.PROFILE, HostedLinks.canonical(Catalog.ORIGIN + "/try/community/index.html"));
        assertNull(HostedLinks.canonical(Catalog.ORIGIN + "/try/store/google.mjs"));
        assertNull(HostedLinks.canonical("https://evil.example/try/store/"));

        String validPng = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB";
        assertTrue(HostedLinks.embeddedImage(HostedLinks.PAGES, validPng, false));
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, validPng, true));
        assertFalse(HostedLinks.embeddedImage(Catalog.STORE, validPng, false));
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, "data:image/svg+xml;base64,PHN2Zz4=", false));
    }

    @Test
    public void sameDeviceApproveTicketAndIncomingStripAuthParams() {
        String approveUrl = Catalog.STORE + "?approve-link=" + HEX_64;
        assertEquals(HEX_64, HostedLinks.sameDeviceApproveTicket(approveUrl));
        assertTrue(HostedLinks.isSameDeviceApproveUrl(approveUrl));
        assertTrue(HostedLinks.hasApproveLinkParam(approveUrl));
        assertNull(HostedLinks.incoming(approveUrl));

        // Mixing approve-link with store auth params fails closed.
        assertNull(HostedLinks.sameDeviceApproveTicket(approveUrl + "&android=" + HEX_64));
        assertTrue(HostedLinks.hasStoreAuthParam(Catalog.STORE + "?pair=1"));
        assertTrue(HostedLinks.isApproveSourcePage(Catalog.STORE));
        assertTrue(HostedLinks.isApproveSourcePage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.isApproveSourcePage(approveUrl));

        String handoffUrl = Catalog.STORE + "?android=" + HEX_64;
        assertTrue(HostedLinks.handoff(handoffUrl));
        assertEquals(HEX_64, HostedLinks.handoffTicket(handoffUrl));
        assertNull(HostedLinks.incoming(handoffUrl));
    }

    @Test
    public void previewLinkAndClassifyHandoffReturnEnforceConfirmationAndPriority() {
        HostedLinks.LinkPreview external = HostedLinks.previewLinkString("https://example.org/docs?foo=bar");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, external.kind);
        assertTrue(external.requiresExplicitConfirm);
        assertTrue(external.isExternal());
        assertEquals("https://example.org/docs", external.url());
        assertTrue(HostedLinks.isSafeExternalHttps("https://example.org/docs"));

        HostedLinks.LinkPreview playerPreview = HostedLinks.previewLinkString(
                Catalog.ORIGIN + "/try/player/?app=snake");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, playerPreview.kind);
        assertEquals("snake", playerPreview.targetApp);
        assertEquals("snake", HostedLinks.extractAppId(Catalog.ORIGIN + "/try/player/?app=snake"));
        assertTrue(HostedLinks.isInLaunchpad(Catalog.ORIGIN + "/try/player/?app=snake"));

        // Failure/expired/cancelled markers override connected=1.
        String retry = Catalog.STORE;
        HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1&status=expired", retry);
        assertEquals(HostedLinks.HandoffOutcome.EXPIRED, expired.outcome);
        assertTrue(expired.isFailure());
        assertTrue(expired.canRetry);
        assertEquals(Catalog.STORE, expired.retryUrl);

        HostedLinks.HandoffNotice cancelled = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?cancelled=1", retry);
        assertEquals(HostedLinks.HandoffOutcome.CANCELLED, cancelled.outcome);

        HostedLinks.HandoffNotice success = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1", retry);
        assertEquals(HostedLinks.HandoffOutcome.SUCCESS, success.outcome);
        assertTrue(success.isSuccess());
        assertFalse(success.canRetry);

        // Cross-origin retry URL is rejected so callers never redirect off-origin.
        assertNull(HostedLinks.safeHandoffRetryUrl("https://evil.example/try/store/"));
        assertFalse(HostedLinks.isSafeRetryUrl(Catalog.STORE + "?method=POST"));
        assertTrue(HostedLinks.isSafeRetryUrl(Catalog.STORE));
    }

    @Test
    public void irohRelayPingAllowsOnlyExactAllowlistedHttpsPingEndpoints() {
        assertFalse(HostedLinks.irohRelayPingHosts().isEmpty());
        String host = HostedLinks.irohRelayPingHosts().get(0);
        String pingUrl = HostedLinks.irohRelayPingUrl(host);
        assertEquals("https://" + host + "/ping", pingUrl);
        assertTrue(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, "https://" + host + "/ping?x=1"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, "http://" + host + "/ping"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, "https://evil.example/ping"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE + "?android=" + HEX_64, pingUrl));
        assertNull(HostedLinks.irohRelayPingUrl("evil.example"));
    }
}
