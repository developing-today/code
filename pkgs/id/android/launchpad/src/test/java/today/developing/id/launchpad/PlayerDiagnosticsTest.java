package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class PlayerDiagnosticsTest {
    @Test public void rendererAndGuestRecordsAreDistinctOneLiners() {
        String renderer = PlayerDiagnostics.rendererGone("asteroids", true, 2);
        String guest = PlayerDiagnostics.guestError("asteroids", "boom\nsecond line",
                "https://appassets.androidplatform.net/try/player/apps/asteroids.mjs?v=3#x", 41);
        assertEquals("renderer-gone app=asteroids crashed=true priority=2", renderer);
        assertEquals("guest-error app=asteroids at=asteroids.mjs:41 boom second line", guest);
        assertFalse(guest.contains("\n"));
        assertTrue(renderer.startsWith("renderer-gone "));
        assertTrue(guest.startsWith("guest-error "));
    }

    @Test public void pageLoadAndHttpRecords() {
        assertEquals("page-finished app=asteroids", PlayerDiagnostics.pageFinished("asteroids"));
        assertEquals("load-error app=none code=-2 net::ERR_FAILED",
                PlayerDiagnostics.loadError(null, -2, "net::ERR_FAILED"));
        assertEquals("http-error app=asteroids status=404 at=player.mjs",
                PlayerDiagnostics.httpError("asteroids", 404, "/try/player/player.mjs"));
    }

    @Test public void idsKeepCatalogCharactersOnly() {
        assertEquals("none", PlayerDiagnostics.id(""));
        assertEquals("a_b_c", PlayerDiagnostics.id("a b\nc"));
        assertEquals(64, PlayerDiagnostics.id("x".repeat(100)).length());
    }

    @Test public void clipFlattensAndBoundsGuestText() {
        assertEquals("", PlayerDiagnostics.clip(null));
        assertEquals("a b", PlayerDiagnostics.clip("a\tb"));
        String clipped = PlayerDiagnostics.clip("y".repeat(500));
        assertEquals(PlayerDiagnostics.MAX_TEXT + 1, clipped.length());
        assertTrue(clipped.endsWith("\u2026"));
        assertEquals(PlayerDiagnostics.MAX_TEXT, PlayerDiagnostics.clip("z".repeat(PlayerDiagnostics.MAX_TEXT)).length());
    }

    @Test public void lastSegmentDropsQueryAndFragment() {
        assertEquals("", PlayerDiagnostics.lastSegment(null));
        assertEquals("game.mjs", PlayerDiagnostics.lastSegment("https://h/a/game.mjs?x=1#y"));
        assertEquals("plain", PlayerDiagnostics.lastSegment("plain"));
    }
}
