package today.developing.id.launchpad;

import org.junit.Test;
import java.util.function.Consumer;

import static org.junit.Assert.*;

public class PageExitTest {
    private static final class Editor implements PageExit.Host {
        final PageExit guard = new PageExit(this);
        Consumer<String> answer;
        Runnable poll, timeout, leave, stay;
        int checks, prompts, exits;

        @Override public void evaluate(String script, Consumer<String> result) {
            answer = result;
            checks++;
        }

        @Override public void later(int delay, Runnable task) {
            if (delay >= 1000) timeout = task;
            else poll = task;
        }

        @Override public void confirm(Runnable leave, Runnable stay) {
            this.leave = leave;
            this.stay = stay;
            prompts++;
        }

        void back() { guard.leave(() -> exits++); }
    }

    @Test public void waitForTheFlushAndIgnoreRepeatedBackAndStaleTimeouts() {
        Editor editor = new Editor();
        editor.back();
        editor.back();
        assertEquals(1, editor.checks);
        editor.answer.accept("0");
        editor.poll.run();
        assertEquals(2, editor.checks);
        assertEquals(0, editor.exits);
        editor.answer.accept("1");
        editor.timeout.run();
        assertEquals(1, editor.exits);
        assertEquals(0, editor.prompts);
    }

    @Test public void aFailedSaveNeedsExplicitConfirmationAndStayAllowsRetry() {
        Editor editor = new Editor();
        editor.back();
        editor.answer.accept("-1");
        editor.stay.run();
        assertEquals(0, editor.exits);
        editor.back();
        editor.answer.accept(null);
        assertEquals(2, editor.prompts);
        editor.leave.run();
        assertEquals(1, editor.exits);
    }

    @Test public void hangingRendererAndLateSuccessCannotOverrideTheDialog() {
        Editor editor = new Editor();
        editor.back();
        editor.timeout.run();
        editor.answer.accept("1");
        assertEquals(1, editor.prompts);
        assertEquals(0, editor.exits);
        editor.stay.run();
        editor.back();
        editor.answer.accept("1");
        assertEquals(1, editor.exits);
    }

    @Test public void leavingTheActivityInvalidatesAllOutstandingCallbacks() {
        Editor editor = new Editor();
        editor.back();
        editor.answer.accept("0");
        Consumer<String> old = editor.answer;
        editor.guard.cancel();
        editor.poll.run();
        editor.timeout.run();
        editor.back();
        old.accept("1");
        assertEquals(2, editor.checks);
        assertEquals(0, editor.exits);
        assertEquals(0, editor.prompts);
        editor.answer.accept("-1");
        editor.guard.cancel();
        editor.leave.run();
        assertEquals(0, editor.exits);
    }

    @Test public void nullActionIsIgnoredAndStateHelpersTrackTransitions() {
        Editor editor = new Editor();
        assertFalse(editor.guard.isPending());
        assertFalse(editor.guard.isConfirming());

        editor.guard.leave(null);
        assertEquals(0, editor.checks);
        assertEquals(0, editor.prompts);
        assertFalse(editor.guard.isPending());

        editor.back();
        assertTrue(editor.guard.isPending());
        assertFalse(editor.guard.isConfirming());

        editor.answer.accept("-1");
        assertTrue(editor.guard.isPending());
        assertTrue(editor.guard.isConfirming());

        editor.stay.run();
        assertFalse(editor.guard.isPending());
        assertFalse(editor.guard.isConfirming());
    }

    @Test(expected = NullPointerException.class)
    public void nullHostIsRejectedAtConstruction() {
        new PageExit(null);
    }

    @Test public void generationAndIdleTrackLifecycleAndStatusCodesStayStrict() {
        Editor editor = new Editor();
        assertTrue(editor.guard.isIdle());
        assertEquals(0, editor.guard.generation());

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertFalse(PageExit.isCleanResult(" 1 "));
        assertFalse(PageExit.isCleanResult("\"1\""));
        assertFalse(PageExit.isCleanResult(null));

        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertFalse(PageExit.isPendingResult("-1"));
        assertFalse(PageExit.isPendingResult(null));

        editor.back();
        int gen1 = editor.guard.generation();
        assertEquals(1, gen1);
        assertFalse(editor.guard.isIdle());

        editor.answer.accept("-1");
        assertFalse(editor.guard.isIdle());
        editor.leave.run();
        assertEquals(1, editor.exits);
        assertTrue(editor.guard.isIdle());
        assertEquals(gen1 + 1, editor.guard.generation());

        // Duplicate confirm callback after finish is ignored.
        editor.leave.run();
        assertEquals(1, editor.exits);
    }
}
