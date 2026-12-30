package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

/**
 * Pure-JVM unit tests for {@link HostedLinks} compact ID encoding, origin and
 * canonical route allowlisting, embedded image checks, and handoff guards.
 */
public final class HostedLinks1622zTest {

    private static String repeatHex(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    @Test
    public void compactEncodesSafeIdsAndRejectsUnsafeParameters() {
        String encoded = HostedLinks.compact("id:alpha-123");
        assertNotNull(encoded);
        assertTrue(encoded.startsWith(Catalog.STORE + "#open="));
        assertTrue(encoded.contains("id%3Aalpha-123"));

        assertNull(HostedLinks.compact(null));
        assertNull(HostedLinks.compact("https://example.com"));
        assertNull(HostedLinks.compact("id:abc?token=secret"));
        assertNull(HostedLinks.compact("id:abc&cap=admin"));
        assertNull(HostedLinks.compact("id:abc//evil.example"));
        assertNull(HostedLinks.compact("id:abc@host"));
    }

    @Test
    public void originResourcePageAndCanonicalEnforceStrictAllowlist() {
        assertTrue(HostedLinks.isSameOrigin(Catalog.ORIGIN + "/try/store/"));
        assertFalse(HostedLinks.isSameOrigin("https://evil.example.com/try/store/"));
        assertFalse(HostedLinks.isSameOrigin("http://id-launchpad.developing-today.workers.dev/try/store/"));

        assertTrue(HostedLinks.resource(Catalog.ORIGIN + "/version"));
        assertTrue(HostedLinks.resource(Catalog.ORIGIN + "/.well-known/id-graph"));
        assertFalse(HostedLinks.resource(Catalog.ORIGIN + "/try/store/google.mjs"));
        assertFalse(HostedLinks.resource(Catalog.ORIGIN + "/try/store/%2e%2e/secret"));

        assertEquals(Catalog.ORIGIN + "/try/store/", HostedLinks.canonical(Catalog.ORIGIN + "/"));
        assertEquals(Catalog.ORIGIN + "/try/super/", HostedLinks.canonical(Catalog.ORIGIN + "/try/super"));
        assertEquals(Catalog.ORIGIN + "/try/pages/", HostedLinks.canonical(Catalog.ORIGIN + "/try/pages/index.html"));
        assertTrue(HostedLinks.pages(Catalog.ORIGIN + "/try/pages/index.html"));
        assertFalse(HostedLinks.pages(Catalog.ORIGIN + "/try/store/"));
    }

    @Test
    public void embeddedImageAllowsOnlySubframePngOrJpegOnPages() {
        String owner = Catalog.ORIGIN + "/try/pages/";
        String validPng = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB";
        assertTrue(HostedLinks.embeddedImage(owner, validPng, false));
        assertFalse(HostedLinks.embeddedImage(owner, validPng, true));
        assertFalse(HostedLinks.embeddedImage(Catalog.ORIGIN + "/try/store/", validPng, false));
        assertFalse(HostedLinks.embeddedImage(owner, "data:image/svg+xml;base64,PHN2Zz4=", false));
    }

    @Test
    public void handoffGoogleAndApproveLinkGuardsValidateFormat() {
        String ticket = repeatHex('a', 64);
        String handoffUrl = Catalog.STORE + "?android=" + ticket;
        assertTrue(HostedLinks.handoff(handoffUrl));
        assertEquals(ticket, HostedLinks.handoffTicket(handoffUrl));
        assertFalse(HostedLinks.accountPage(handoffUrl));

        assertFalse(HostedLinks.handoff(Catalog.STORE + "?android=short"));
        assertNull(HostedLinks.handoffTicket(Catalog.STORE + "?android=short"));

        String googleUrl = Catalog.STORE + "?native-google=1";
        assertTrue(HostedLinks.google(Catalog.STORE, googleUrl, true));
        assertFalse(HostedLinks.google(Catalog.STORE, googleUrl, false));
        assertFalse(HostedLinks.google(Catalog.ORIGIN + "/try/pages/", googleUrl, true));

        assertTrue(HostedLinks.hasApproveLinkParam(Catalog.STORE + "?approve-link=1"));
        assertFalse(HostedLinks.hasApproveLinkParam(Catalog.STORE + "?appearance=1"));
    }
}
