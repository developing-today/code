package today.developing.id.launchpad;

import org.junit.Test;
import java.util.Arrays;
import static org.junit.Assert.assertEquals;
import static today.developing.id.launchpad.NotebookExit.Decision.*;

public class NotebookExitTest {
    @Test public void onlyAnExplicitCleanResultAllowsLeavingWithoutConfirmation() {
        // Oracle: only JS boolean true proves a live clean editor, any other value needs confirmation.
        NotebookExit exit = new NotebookExit();
        for (String unknown : Arrays.asList(null, "null", "", "false", "undefined", "\"true\"", "0")) {
            long token = exit.begin();
            assertEquals(CONFIRM, exit.result(token, unknown));
            assertEquals(IGNORE, exit.result(token, "true"));
        }
        long token = exit.begin();
        assertEquals(LEAVE, exit.result(token, "true"));
        assertEquals(IGNORE, exit.result(token, null));
    }

    @Test public void lateCallbackCannotAffectAnotherDocument() {
        // Oracle: page change, destruction or a new request invalidate earlier callbacks.
        NotebookExit exit = new NotebookExit();
        long first = exit.begin();
        exit.cancel();
        assertEquals(IGNORE, exit.result(first, "true"));
        long second = exit.begin();
        assertEquals(IGNORE, exit.result(first, "true"));
        assertEquals(CONFIRM, exit.result(second, "false"));
    }

    @Test public void cancelAdvancesGenerationAndNonPositiveTokensAreIgnored() {
        NotebookExit exit = new NotebookExit();
        assertEquals(false, exit.isChecking());
        assertEquals(0L, exit.generation());

        long first = exit.begin();
        assertEquals(true, exit.isChecking());
        assertEquals(first, exit.generation());
        assertEquals(IGNORE, exit.result(0L, "true"));
        assertEquals(IGNORE, exit.result(-1L, "true"));
        assertEquals(true, exit.isChecking());

        exit.cancel();
        assertEquals(false, exit.isChecking());
        assertEquals(first + 1L, exit.generation());
        assertEquals(IGNORE, exit.result(first, "true"));
    }

    @Test public void currentTokenTimeoutAndCleanValueBehaveFailClosed() {
        NotebookExit exit = new NotebookExit();
        assertEquals(true, NotebookExit.isCleanValue("true"));
        assertEquals(false, NotebookExit.isCleanValue("TRUE"));
        assertEquals(false, NotebookExit.isCleanValue("false"));
        assertEquals(false, NotebookExit.isCleanValue(null));

        assertEquals(false, exit.isCurrentToken(0L));
        assertEquals(false, exit.isCurrentToken(1L));

        long first = exit.begin();
        assertEquals(true, exit.isCurrentToken(first));
        assertEquals(false, exit.isCurrentToken(first + 1L));

        long second = exit.begin();
        assertEquals(false, exit.isCurrentToken(first));
        assertEquals(true, exit.isCurrentToken(second));
        assertEquals(IGNORE, exit.timeout(first));
        assertEquals(CONFIRM, exit.timeout(second));
        assertEquals(false, exit.isChecking());
        assertEquals(false, exit.isCurrentToken(second));
        assertEquals(IGNORE, exit.timeout(second));
    }
}
