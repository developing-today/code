package today.developing.id.launchpad;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

public class AtlasSearchScreen0627zTest {
    @Test
    public void unconfiguredBuildOverridesAllSessions() {
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, null));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.UNVERIFIED));
        assertEquals(AtlasSearchScreen.State.NOT_CONFIGURED,
                AtlasSearchScreen.initial(false, AppSession.REVOKED));
    }

    @Test
    public void configuredBuildMapsSessionStates() {
        assertEquals(AtlasSearchScreen.State.CHECKING,
                AtlasSearchScreen.initial(true, null));
        assertEquals(AtlasSearchScreen.State.CHECKING,
                AtlasSearchScreen.initial(true, AppSession.CHECKING));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.GUEST));
        assertEquals(AtlasSearchScreen.State.UNVERIFIED,
                AtlasSearchScreen.initial(true, AppSession.UNVERIFIED));
        assertEquals(AtlasSearchScreen.State.SIGNED_OUT,
                AtlasSearchScreen.initial(true, AppSession.REVOKED));
    }

    @Test
    public void afterSearchDistinguishesFailedEmptyAndResults() {
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(null));
        assertEquals(AtlasSearchScreen.State.FAILED,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.fail("scope mismatch")));
        assertEquals(AtlasSearchScreen.State.EMPTY,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(Collections.emptyList())));

        AtlasSearch.Result row = new AtlasSearch.Result("Doc", "snippet", "full text");
        assertEquals(AtlasSearchScreen.State.RESULTS,
                AtlasSearchScreen.afterSearch(AtlasSearch.Outcome.ok(Arrays.asList(row))));
    }

    @Test
    public void allStatesHaveNonEmptyMessagesAndScopeNoteDescribesVisibility() {
        assertEquals(9, AtlasSearchScreen.State.values().length);
        assertTrue(AtlasSearchScreen.message(AtlasSearchScreen.State.UNVERIFIED).contains("retry"));
        for (AtlasSearchScreen.State state : AtlasSearchScreen.State.values()) {
            String msg = AtlasSearchScreen.message(state);
            assertNotNull("message should not be null for " + state, msg);
            assertFalse("message should not be empty for " + state, msg.trim().isEmpty());
        }
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("public"));
        assertTrue(AtlasSearchScreen.SCOPE_NOTE.contains("Group messages"));
    }
}
