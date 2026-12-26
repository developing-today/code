package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import org.junit.Test;

/** Additive JUnit 4 tests for {@link HostedLinks} (Refs #14941). */
public final class HostedLinks2222zTest {

    private static String hex64(char c) {
        char[] chars = new char[64];
        Arrays.fill(chars, c);
        return new String(chars);
    }

    @Test
    public void compactIdsRejectSensitiveParamsAndCanonicalNormalizesDirectoryAliases() {
        assertTrue(HostedLinks.isCompactId("id:app:notebook"));
        assertFalse(HostedLinks.isCompactId("id:app:notebook?token=secret"));
        assertFalse(HostedLinks.isCompactId("id:app:notebook?pair=1"));
        assertFalse(HostedLinks.isCompactId("id://evil.example/app"));

        assertEquals(Catalog.STORE, HostedLinks.canonical(Catalog.ORIGIN + "/"));
        assertEquals(Catalog.ORIGIN + "/try/super/", HostedLinks.canonical(Catalog.ORIGIN + "/try/super"));
        assertEquals(Catalog.ORIGIN + "/try/pages/", HostedLinks.canonical(Catalog.ORIGIN + "/try/pages/index.html"));
        assertNull(HostedLinks.canonical("https://evil.example/try/store/"));
    }

    @Test
    public void previewLinkStringClassifiesLaunchpadHandoffExternalAndInvalidTargets() {
        HostedLinks.LinkPreview appPreview = HostedLinks.previewLinkString(
                Catalog.ORIGIN + "/try/player/?app=notebook");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, appPreview.kind);
        assertEquals("notebook", appPreview.targetApp);
        assertTrue(appPreview.requiresExplicitConfirm);
        assertEquals("notebook", HostedLinks.extractAppId(Catalog.ORIGIN + "/try/player/?app=notebook"));

        String handoffUrl = Catalog.STORE + "?android=" + hex64('a');
        HostedLinks.LinkPreview handoffPreview = HostedLinks.previewLinkString(handoffUrl);
        assertEquals(HostedLinks.LinkKind.HANDOFF, handoffPreview.kind);
        assertTrue(handoffPreview.isHandoff());
        assertEquals(hex64('a'), HostedLinks.handoffTicket(handoffUrl));

        HostedLinks.LinkPreview external = HostedLinks.previewLinkString("https://example.org/docs?next=//other.org");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, external.kind);
        assertTrue(external.isExternal());
        assertTrue(HostedLinks.isSafeExternalHttps("https://example.org/docs"));

        // Non-default port on Launchpad's own hostname must be rejected.
        HostedLinks.LinkPreview spoofPort = HostedLinks.previewLinkString(Catalog.ORIGIN + ":8443/try/store/");
        assertEquals(HostedLinks.LinkKind.INVALID, spoofPort.kind);
        assertFalse(spoofPort.canOpen());
    }

    @Test
    public void handoffReturnClassifierEnforcesFailurePriorityAndSafeRetryUrls() {
        String retry = Catalog.STORE + "?android=" + hex64('b');
        assertTrue(HostedLinks.isSafeRetryUrl(retry));
        assertNull(HostedLinks.safeHandoffRetryUrl("https://evil.example/retry"));
        assertNull(HostedLinks.safeHandoffRetryUrl(Catalog.STORE + "?approve-link=" + hex64('c')));

        HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1&expired=1", retry);
        assertEquals(HostedLinks.HandoffOutcome.EXPIRED, expired.outcome);
        assertTrue(expired.isFailure());
        assertTrue(expired.canRetry);
        assertEquals(retry, expired.retryUrl);

        HostedLinks.HandoffNotice cancelled = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?status=cancelled", retry);
        assertEquals(HostedLinks.HandoffOutcome.CANCELLED, cancelled.outcome);
        assertTrue(cancelled.isFailure());

        HostedLinks.HandoffNotice success = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1", retry);
        assertEquals(HostedLinks.HandoffOutcome.SUCCESS, success.outcome);
        assertTrue(success.isSuccess());
        assertFalse(success.canRetry);
    }

    @Test
    public void approveTicketAndIrohRelayPingEnforceExactAllowlists() {
        String ticket = hex64('f');
        assertEquals(ticket, HostedLinks.sameDeviceApproveTicket(Catalog.STORE + "?approve-link=" + ticket));
        assertTrue(HostedLinks.isSameDeviceApproveUrl(Catalog.STORE + "?approve-link=" + ticket));
        assertNull(HostedLinks.sameDeviceApproveTicket(Catalog.STORE + "?approve-link=" + ticket + "&pair=1"));
        assertNull(HostedLinks.sameDeviceApproveTicket(Catalog.ORIGIN + "/try/pages/?approve-link=" + ticket));

        String relayHost = HostedLinks.irohRelayPingHosts().get(0);
        String pingUrl = HostedLinks.irohRelayPingUrl(relayHost);
        assertNotNull(pingUrl);
        assertTrue(HostedLinks.isIrohRelayHost(relayHost));
        assertTrue(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, pingUrl + "?x=1"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE, "https://evil.example/ping"));
        assertFalse(HostedLinks.irohRelayPing(Catalog.STORE + "?android=" + ticket, pingUrl));
    }
}
