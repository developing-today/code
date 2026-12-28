package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** Edge-case regression tests for {@link HostedLinks}. Refs #20785, #20792. */
public final class HostedLinks0828zTest {

    private static final String HEX_64 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    public void compactIdsEncodeSafeTargetsAndRejectUnsafeTokensOrAuthorities() {
        String encoded = HostedLinks.compact("id:app:tetris");
        assertNotNull(encoded);
        assertTrue(encoded.startsWith(Catalog.STORE + "#open="));
        assertTrue(HostedLinks.isCompactId("id:app:tetris"));
        assertEquals("tetris", HostedLinks.extractAppId("id:app:tetris"));

        assertNull(HostedLinks.compact("id:app://evil"));
        assertNull(HostedLinks.compact("id:app:tetris?token=secret"));
        assertNull(HostedLinks.compact("id:app:user@host"));
        assertFalse(HostedLinks.isCompactId("https://example.com"));
    }

    @Test
    public void canonicalAndResourceRulesNormalizeDirectoriesAndBlockForbiddenPaths() {
        assertEquals(Catalog.STORE, HostedLinks.canonical(Catalog.ORIGIN + "/"));
        assertEquals(HostedLinks.PAGES, HostedLinks.canonical(Catalog.ORIGIN + "/try/pages/index.html"));
        assertEquals(HostedLinks.PAGES, HostedLinks.canonical(Catalog.ORIGIN + "/try/pages"));
        assertTrue(HostedLinks.pages(Catalog.ORIGIN + "/try/pages"));
        assertTrue(HostedLinks.resource(Catalog.ORIGIN + "/.well-known/id-run-keys.json"));
        assertFalse(HostedLinks.resource(Catalog.ORIGIN + "/try/store/google.mjs"));
        assertFalse(HostedLinks.page(Catalog.ORIGIN + "/try/pages/%2e%2e/secret"));
    }

    @Test
    public void previewLinkStringClassifiesInLaunchpadExternalHandoffAndInvalidLinks() {
        HostedLinks.LinkPreview appPreview = HostedLinks.previewLinkString(Catalog.ORIGIN + "/try/player/?app=tetris");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, appPreview.kind);
        assertEquals("tetris", appPreview.targetApp);
        assertTrue(appPreview.canOpen());
        assertTrue(appPreview.requiresExplicitConfirm);

        HostedLinks.LinkPreview ext = HostedLinks.previewLinkString("https://example.org/docs?method=POST");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, ext.kind);
        assertTrue(ext.isExternal());
        assertTrue(ext.requiresExplicitConfirm);
        assertEquals("https://example.org/docs", ext.canonicalUrl);
        assertTrue(HostedLinks.isSafeExternalHttps("https://example.org/docs"));

        String handoffUrl = Catalog.STORE + "?android=" + HEX_64;
        HostedLinks.LinkPreview handoff = HostedLinks.previewLinkString(handoffUrl);
        assertEquals(HostedLinks.LinkKind.HANDOFF, handoff.kind);
        assertTrue(handoff.isHandoff());
        assertEquals(HEX_64, HostedLinks.handoffTicket(handoffUrl));

        // Approval link params and non-default Launchpad ports fail closed as INVALID.
        HostedLinks.LinkPreview approveBlocked = HostedLinks.previewLinkString(
                Catalog.STORE + "?approve-link=" + HEX_64);
        assertEquals(HostedLinks.LinkKind.INVALID, approveBlocked.kind);
        assertFalse(approveBlocked.canOpen());
        assertEquals(HEX_64, HostedLinks.sameDeviceApproveTicket(Catalog.STORE + "?approve-link=" + HEX_64));
    }

    @Test
    public void classifyHandoffReturnPrioritizesFailureOverSuccessAndGuardsRetryUrl() {
        String retry = Catalog.STORE + "?android=" + HEX_64;

        // Expired overrides connected=1.
        HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1&expired=1", retry);
        assertEquals(HostedLinks.HandoffOutcome.EXPIRED, expired.outcome);
        assertTrue(expired.isFailure());
        assertTrue(expired.canRetry);
        assertEquals(retry, expired.retryUrl);

        HostedLinks.HandoffNotice cancelled = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?status=access_denied", "https://evil.example/retry");
        assertEquals(HostedLinks.HandoffOutcome.CANCELLED, cancelled.outcome);
        assertFalse(cancelled.canRetry);
        assertNull(cancelled.retryUrl);

        HostedLinks.HandoffNotice ok = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?status=approved", retry);
        assertEquals(HostedLinks.HandoffOutcome.SUCCESS, ok.outcome);
        assertTrue(ok.isSuccess());
        assertFalse(ok.canRetry);
    }

    @Test
    public void irohRelayPingAllowsOnlyExactAllowlistedHttpsPingEndpoints() {
        String host = HostedLinks.irohRelayPingHosts().get(0);
        String pingUrl = HostedLinks.irohRelayPingUrl(host);
        assertEquals("https://" + host + "/ping", pingUrl);
        assertTrue(HostedLinks.isIrohRelayHost("relay.security.cab"));
        assertFalse(HostedLinks.isIrohRelayHost("evil.relay.n0.iroh.link"));
        assertNull(HostedLinks.irohRelayPingUrl("evil.relay.n0.iroh.link"));

        assertTrue(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl + "?x=1"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, "https://" + host + ":443/ping"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE + "?android=" + HEX_64, pingUrl));
    }
}
