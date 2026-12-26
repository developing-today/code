package today.developing.id.launchpad;

import org.junit.Test;

import java.util.List;

import static org.junit.Assert.*;

public class AtlasSearchScreenTest {
    @Test public void unconfiguredBuildNeverCallsOut() {
        // Oracle: the client contract (#30921) — an unconfigured
        // build reports not-configured and never calls out,
        // whatever the session says.
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, null));
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.NOT_CONFIGURED)
                .contains("isn't enabled"));
    }

    @Test public void sessionDecidesReadyVsSignedOut() {
        // Oracle: the surface's pre-search states — still checking
        // renders as checking; a settled signed-out session renders
        // as the sign-in state, not an error.
        assertEquals(AtlasSearchScreen.State.CHECKING,
                AtlasSearchScreen.initial(true, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.CHECKING,
                AtlasSearchScreen.initial(true, null));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.REVOKED));
    }

    @Test public void outcomeDecidesResultsEmptyOrFailed() {
        // Oracle: a refused answer (scope echo mismatch, failed
        // group) is the FAILED state with the refusal as its
        // message; an ok answer with no rows is EMPTY, not a
        // failure.
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.fail("boom")));
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(null));
        assertEquals(AtlasSearchScreen.State.EMPTY,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(List.of())));
        assertEquals(AtlasSearchScreen.State.RESULTS,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(
                        List.of(new AtlasSearch.Result("t", "s", "x")))));
    }

    @Test public void scopeNoteStatesTheVisibilityModel() {
        // Oracle: Drew's visibility model (2026-12-24) — the note
        // the surface stands under names the sign-in scope and the
        // unlisted class for group messages.
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("Scoped to your sign-in"));
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("unlisted for non-admins"));
    }
}
