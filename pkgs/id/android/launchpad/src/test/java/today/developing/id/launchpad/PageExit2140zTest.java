package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import org.junit.Test;

public final class PageExit2140zTest {
    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> callbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCalls;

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
            confirmCalls++;
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test(expected = NullPointerException.class)
    public void constructorRejectsNullHost() {
        new PageExit(null);
    }

    @Test
    public void staticPredicatesAndScriptsMatchContract() {
        assertEquals(8000, PageExit.FLUSH_TIMEOUT_MS);
        assertEquals(100, PageExit.POLL_INTERVAL_MS);
        assertEquals(80, PageExit.maxPollAttempts());

        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("1"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertTrue(PageExit.isDirtyOrErrorResult(""));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));

        assertTrue(PageExit.buildStartScript(7).contains("{ id:7, status:0 }"));
        assertTrue(PageExit.buildPollScript(7).contains("s.id !== 7"));
    }

    @Test
    public void pendingPollThenCleanRunsLeaveOnceAndIgnoresLateTimeout() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertFalse(exit.leaveIfIdle(null));

        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertFalse(exit.canStartLeave());
        assertFalse(exit.leaveIfIdle(leaves::incrementAndGet));
        assertEquals(1, exit.generation());
        assertTrue(exit.isCurrentGeneration(1));
        assertEquals(Integer.valueOf(PageExit.FLUSH_TIMEOUT_MS), host.delays.get(0));

        // First evaluation reports pending ("0"), scheduling a 100ms poll.
        host.callbacks.get(0).accept("0");
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        // Run poll timer, then return clean ("1").
        host.timers.get(1).run();
        assertEquals(2, host.callbacks.size());
        host.callbacks.get(1).accept("1");

        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
        assertEquals(0, host.confirmCalls);

        // Late flush timeout after completion must be ignored.
        host.timers.get(0).run();
        assertEquals(1, leaves.get());
        assertEquals(0, host.confirmCalls);
    }

    @Test
    public void timeoutAndDirtyPathsConfirmAndRespectStayOrCancel() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        // Trigger timeout before evaluate callback arrives.
        host.timers.get(0).run();
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());
        assertEquals(1, host.confirmCalls);

        // Stale evaluate callback during confirmation must be ignored.
        host.callbacks.get(0).accept("1");
        assertEquals(0, leaves.get());
        assertTrue(exit.isConfirming());

        // Choosing stay returns to idle without invoking leave action.
        host.confirmStay.run();
        assertTrue(exit.isIdle());
        assertEquals(0, leaves.get());

        // Second leave: dirty result -> confirm -> leave.
        exit.leave(leaves::incrementAndGet);
        host.callbacks.get(1).accept("-1");
        assertEquals(2, host.confirmCalls);
        host.confirmLeave.run();
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());
    }
}
