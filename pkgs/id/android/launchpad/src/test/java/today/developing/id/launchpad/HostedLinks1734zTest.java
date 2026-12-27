package today.developing.id.launchpad;

import java.util.List;
import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/** Pure-JVM JUnit 4 tests for {@link HostedLinks} compact IDs, link previews, and origin rules. */
public final class HostedLinks1734zTest {

    @Test
    public void compactEncodesSafeIdsAndRejectsUnsafeInputs() {
        String encoded = HostedLinks.compact("id:alpha-1");
        assertNotNull(encoded);
        assertTrue(encoded.startsWith(Catalog.STORE + "#open="));
        assertTrue(HostedLinks.isCompactId("id:alpha-1"));

        assertNull(HostedLinks.compact(null));
        assertNull(HostedLinks.compact("https://example.com"));
        assertNull(HostedLinks.compact("id:alpha?token=secret"));
        assertNull(HostedLinks.compact("id:alpha//beta"));
        assertFalse(HostedLinks.isCompactId("https://example.com"));
    }

    @Test
    public void originHostAndExternalHttpsPredicatesMatchLaunchpadPolicy() {
        assertTrue(HostedLinks.isSameOrigin(Catalog.STORE));
        assertFalse(HostedLinks.isSameOrigin("https://example.com/try/store/"));
        assertFalse(HostedLinks.isSameOrigin("http://id-launchpad.developing-today.workers.dev/try/store/"));

        assertTrue(HostedLinks.isLaunchpadHost("id-launchpad.developing-today.workers.dev"));
        assertFalse(HostedLinks.isLaunchpadHost("example.com"));

        assertTrue(HostedLinks.isSafeExternalHttps("https://example.com/docs"));
        assertFalse(HostedLinks.isSafeExternalHttps(Catalog.STORE));
        assertFalse(HostedLinks.isSafeExternalHttps("http://example.com/docs"));
        assertFalse(HostedLinks.isSafeExternalHttps("javascript:alert(1)"));
    }

    @Test
    public void previewLinkStringClassifiesCompactExternalAndInvalidLinks() {
        HostedLinks.LinkPreview compactPreview = HostedLinks.previewLinkString("id:super");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, compactPreview.kind);
        assertTrue(compactPreview.canOpen());
        assertTrue(compactPreview.requiresExplicitConfirm);
        assertEquals(Catalog.ORIGIN, compactPreview.origin());

        HostedLinks.LinkPreview externalPreview = HostedLinks.previewLinkString("https://example.com/path?x=1");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, externalPreview.kind);
        assertTrue(externalPreview.isExternal());
        assertTrue(externalPreview.canOpen());
        assertTrue(externalPreview.requiresExplicitConfirm);

        HostedLinks.LinkPreview invalidScheme = HostedLinks.previewLinkString("javascript:alert(1)");
        assertEquals(HostedLinks.LinkKind.INVALID, invalidScheme.kind);
        assertFalse(invalidScheme.canOpen());

        HostedLinks.LinkPreview invalidNull = HostedLinks.previewLinkString(null);
        assertEquals(HostedLinks.LinkKind.INVALID, invalidNull.kind);
        assertFalse(invalidNull.canOpen());
    }

    @Test
    public void approveSourcePageAndAuthParamGuards() {
        assertTrue(HostedLinks.isApproveSourcePage(Catalog.STORE));
        assertTrue(HostedLinks.isApproveSourcePage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.isApproveSourcePage(Catalog.STORE + "?approve-link=abc"));
        assertFalse(HostedLinks.isApproveSourcePage("https://example.com/try/store/"));

        assertTrue(HostedLinks.hasApproveLinkParam(Catalog.STORE + "?approve-link=abc"));
        assertFalse(HostedLinks.hasApproveLinkParam(Catalog.STORE));

        assertTrue(HostedLinks.hasStoreAuthParam(Catalog.STORE + "?android=1"));
        assertTrue(HostedLinks.hasStoreAuthParam(Catalog.STORE + "?pair=1"));
        assertFalse(HostedLinks.hasStoreAuthParam(Catalog.STORE));
    }

    @Test
    public void embeddedImageRequiresPagesOwnerAndSubframe() {
        String tinyPng = "data:image/png;base64,iVBORw0KGgo=";
        assertTrue(HostedLinks.embeddedImage(HostedLinks.PAGES, tinyPng, false));
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, tinyPng, true));
        assertFalse(HostedLinks.embeddedImage(Catalog.STORE, tinyPng, false));
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, "data:text/html,<b>x</b>", false));
    }

    @Test
    public void irohRelayPingHostsAndUrlsAreWellFormed() {
        List<String> hosts = HostedLinks.irohRelayPingHosts();
        assertNotNull(hosts);
        assertFalse(hosts.isEmpty());

        String firstHost = hosts.get(0);
        assertTrue(HostedLinks.isIrohRelayHost(firstHost));
        assertFalse(HostedLinks.isIrohRelayHost("evil.example"));

        String pingUrl = HostedLinks.irohRelayPingUrl(firstHost);
        assertNotNull(pingUrl);
        assertTrue(pingUrl.startsWith("https://" + firstHost));
    }
}
