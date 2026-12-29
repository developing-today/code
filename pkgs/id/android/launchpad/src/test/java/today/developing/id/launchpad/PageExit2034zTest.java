package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import static org.junit.Assert.*;

public class PageExit2034zTest {
    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> evalCallbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCount;

        @Override public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            evalCallbacks.add(result);
        }

        @Override public void later(int delayMillis, Runnable task) {
            delays.add(delayMillis);
            timers.add(task);
        }

        @Override public void confirm(Runnable leave, Runnable stay) {
            confirmCount++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test(expected = NullPointerException.class)
    public void constructorRejectsNullHost() {
        new PageExit(null);
    }

    @Test public void resultClassificationHelpers() {
        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertFalse(PageExit.isCleanResult("-1"));
        assertFalse(PageExit.isCleanResult(null));

        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertFalse(PageExit.isPendingResult(null));
    }

    @Test public void cleanExitCompletesImmediatelyAndIgnoresReentrantLeave() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        assertTrue(exit.isIdle());
        assertEquals(0, exit.generation());

        // Null action is a no-op.
        exit.leave(null);
        assertTrue(exit.isIdle());
        assertEquals(0, exit.generation());

        int[] runs = {0};
        exit.leave(() -> runs[0]++);
        assertTrue(exit.isPending());
        assertFalse(exit.isIdle());
        assertFalse(exit.isConfirming());
        assertEquals(1, exit.generation());
        assertEquals(1, host.scripts.size());
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // Second leave while pending is ignored.
        exit.leave(() -> runs[0] += 100);
        assertEquals(1, host.scripts.size());

        // Clean result finishes and resets state.
        host.evalCallbacks.get(0).accept("1");
        assertEquals(1, runs[0]);
        assertTrue(exit.isIdle());
        assertEquals(2, exit.generation());

        // Firing the original timeout afterwards is a stale no-op.
        host.timers.get(0).run();
        assertEquals(0, host.confirmCount);
        assertEquals(1, runs[0]);
    }

    @Test public void pendingPollCompletesOnCleanSecondCheckAndCancelInvalidatesStalePoll() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] runs = {0};

        exit.leave(() -> runs[0]++);
        host.evalCallbacks.get(0).accept("0");
        assertTrue(exit.isPending());
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        // Poll fires and returns clean.
        host.timers.get(1).run();
        assertEquals(2, host.scripts.size());
        host.evalCallbacks.get(1).accept("1");
        assertEquals(1, runs[0]);
        assertTrue(exit.isIdle());

        // Start a second exit, enter poll, then cancel before poll runs.
        exit.leave(() -> runs[0] += 10);
        int evalIdx = host.evalCallbacks.size() - 1;
        host.evalCallbacks.get(evalIdx).accept("0");
        int pollTimerIdx = host.timers.size() - 1;
        exit.cancel();
        assertTrue(exit.isIdle());

        int scriptsBefore = host.scripts.size();
        host.timers.get(pollTimerIdx).run();
        assertEquals(scriptsBefore, host.scripts.size());
        assertEquals(1, runs[0]);
    }

    @Test public void failureAndTimeoutPromptConfirmationForLeaveAndStay() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] runs = {0};

        exit.leave(() -> runs[0]++);
        host.evalCallbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertFalse(exit.isIdle());
        assertEquals(1, host.confirmCount);

        // Choosing stay clears state without running the action.
        host.confirmStay.run();
        assertEquals(0, runs[0]);
        assertTrue(exit.isIdle());
        assertFalse(exit.isConfirming());

        // Next exit times out -> confirm -> choosing leave executes action.
        exit.leave(() -> runs[0]++);
        int timeoutIdx = host.timers.size() - 1;
        host.timers.get(timeoutIdx).run();
        assertTrue(exit.isConfirming());
        assertEquals(2, host.confirmCount);
        host.confirmLeave.run();
        assertEquals(1, runs[0]);
        assertTrue(exit.isIdle());
    }
}
