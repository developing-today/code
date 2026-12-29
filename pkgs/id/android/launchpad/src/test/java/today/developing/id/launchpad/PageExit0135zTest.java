package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import static org.junit.Assert.*;

public class PageExit0135zTest {

    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> callbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCount;

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            callbacks.add(result);
        }

        @Override
        public void later(int delayMillis, Runnable task) {
            delays.add(delayMillis);
            timers.add(task);
        }

        @Override
        public void confirm(Runnable leave, Runnable stay) {
            confirmCount++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void constantsAndResultHelpersMatchContract() {
        assertEquals(8000, PageExit.FLUSH_TIMEOUT_MS);
        assertEquals(100, PageExit.POLL_INTERVAL_MS);

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertFalse(PageExit.isCleanResult("-1"));
        assertFalse(PageExit.isCleanResult(null));

        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertFalse(PageExit.isPendingResult(null));
    }

    @Test
    public void cleanResultRunsActionOnceAndIgnoresLateTimeout() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        assertTrue(exit.isIdle());
        assertFalse(exit.isPending());
        assertFalse(exit.isConfirming());
        assertEquals(0, exit.generation());

        int[] runs = {0};
        exit.leave(() -> runs[0]++);
        assertTrue(exit.isPending());
        assertFalse(exit.isIdle());
        assertEquals(1, exit.generation());
        assertEquals(1, host.scripts.size());
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // Second leave while pending is ignored.
        exit.leave(() -> runs[0] += 100);
        assertEquals(1, host.scripts.size());

        host.callbacks.get(0).accept("1");
        assertEquals(1, runs[0]);
        assertTrue(exit.isIdle());
        assertEquals(2, exit.generation());

        // Firing the original timeout after completion is a no-op.
        host.timers.get(0).run();
        assertEquals(0, host.confirmCount);
        assertEquals(1, runs[0]);
    }

    @Test
    public void pendingResultPollsUntilCleanAndCancelInvalidatesStaleCallbacks() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] runs = {0};

        exit.leave(() -> runs[0]++);
        host.callbacks.get(0).accept("0");
        assertTrue(exit.isPending());
        assertFalse(exit.isConfirming());
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        // Cancel before poll timer fires.
        exit.cancel();
        assertTrue(exit.isIdle());
        host.timers.get(1).run();
        assertEquals(1, host.scripts.size());
        assertEquals(0, runs[0]);
    }

    @Test
    public void dirtyOrTimedOutExitPromptsConfirmationForLeaveAndStay() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        int[] runs = {0};

        exit.leave(() -> runs[0]++);
        host.callbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertEquals(1, host.confirmCount);

        // User chooses Stay -> does not run action, returns to idle.
        host.confirmStay.run();
        assertEquals(0, runs[0]);
        assertTrue(exit.isIdle());

        // Second attempt times out -> prompts confirm -> user chooses Leave.
        exit.leave(() -> runs[0]++);
        host.timers.get(1).run();
        assertTrue(exit.isConfirming());
        assertEquals(2, host.confirmCount);
        host.confirmLeave.run();
        assertEquals(1, runs[0]);
        assertTrue(exit.isIdle());
    }
}
