package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure-JVM navigation contract tests for {@link HostedActivity#resolveAppPageUrl},
 * {@link PlayerActivity#appPageUrlForPath}, {@link CatalogRouting#supportsRoom},
 * and {@link HostedLinks} canonical URLs.
 */
public final class HostedAndPlayerNavigationTest {

    @Test public void hostedActivityResolvesCurrentAppPageUrlForPlayerListingSuperAndFallback() {
        assertEquals(Catalog.listingUrl("pacifism"),
                HostedActivity.resolveAppPageUrl(Catalog.ORIGIN + "/try/player/?app=pacifism", null));
        assertEquals(Catalog.listingUrl("forums"),
                HostedActivity.resolveAppPageUrl(Catalog.ORIGIN + "/try/player/?app=forums&room=books", null));
        assertEquals(Catalog.listingUrl("vault"),
                HostedActivity.resolveAppPageUrl(Catalog.STORE + "?id=vault", null));
        assertEquals(Catalog.listingUrl("super"),
                HostedActivity.resolveAppPageUrl(CatalogRouting.SUPER_URL, null));
        // Falls back to initial URL when current WebView URL is not an app page.
        assertEquals(Catalog.listingUrl("chess"),
                HostedActivity.resolveAppPageUrl(Catalog.ORIGIN + "/try/community/",
                        Catalog.ORIGIN + "/try/player/?app=chess"));
        assertEquals(Catalog.listingUrl("super"),
                HostedActivity.resolveAppPageUrl(null, CatalogRouting.SUPER_URL));
        // Falls back to Store root when neither URL names an app.
        assertEquals(Catalog.STORE,
                HostedActivity.resolveAppPageUrl(Catalog.ORIGIN + "/try/pages/", Catalog.ORIGIN + "/try/community/"));
        assertEquals(Catalog.STORE, HostedActivity.resolveAppPageUrl(null, null));
    }

    @Test public void playerActivityAppPageRoutingResolvesPlayerListingSuperAndFallback() {
        assertEquals(Catalog.listingUrl("asteroids"),
                PlayerActivity.appPageUrlForPath("/try/player/?app=asteroids"));
        assertEquals(Catalog.listingUrl("super"),
                PlayerActivity.appPageUrlForPath("/try/super/"));
        assertEquals(Catalog.listingUrl("vault"),
                PlayerActivity.appPageUrlForPath("/try/store/?id=vault"));
        assertEquals(Catalog.STORE, PlayerActivity.appPageUrlForPath("/try/pages/"));
        assertEquals(Catalog.STORE, PlayerActivity.appPageUrlForPath(""));
        assertEquals(Catalog.STORE, PlayerActivity.appPageUrlForPath(null));
    }

    @Test public void catalogRoutingSupportsRoomsForCanonicalForumsLegacyPhpbbAndIrcOnly() {
        assertTrue(CatalogRouting.supportsRoom("forums"));
        assertTrue(CatalogRouting.supportsRoom("phpbb"));
        assertTrue(CatalogRouting.supportsRoom("irc"));
        assertFalse(CatalogRouting.supportsRoom("chess"));
        assertFalse(CatalogRouting.supportsRoom("vault"));
        assertFalse(CatalogRouting.supportsRoom("super"));
        assertFalse(CatalogRouting.supportsRoom(null));
        assertFalse(CatalogRouting.supportsRoom(""));

        assertEquals(Catalog.ORIGIN + "/try/player/?app=forums&room=general",
                CatalogRouting.playerUrl("forums", "general"));
        assertEquals(Catalog.ORIGIN + "/try/player/?app=chess",
                CatalogRouting.playerUrl("chess", "general"));
    }

    @Test public void hostedLinksCanonicalizesAndSharesPlatformAndAppUrls() {
        assertEquals(Catalog.ORIGIN + "/try/platforms/",
                HostedLinks.canonical(Catalog.ORIGIN + "/try/platforms"));
        assertEquals(Catalog.ORIGIN + "/try/platforms/?id=roc-ssh",
                HostedLinks.canonical(Catalog.ORIGIN + "/try/platforms?id=roc-ssh"));
        assertEquals(Catalog.ORIGIN + "/try/platforms/?id=id-native-shell",
                HostedLinks.share(Catalog.ORIGIN + "/try/platforms/?id=id-native-shell"));
        assertTrue(HostedLinks.page(Catalog.ORIGIN + "/try/platforms/?id=roc-stdio"));
        assertEquals(Catalog.ORIGIN + "/try/player/?app=forums&room=books",
                HostedLinks.share(Catalog.ORIGIN + "/try/player/?app=forums&room=books"));
        assertEquals(Catalog.STORE, HostedLinks.canonical(Catalog.ORIGIN + "/"));
    }
}
