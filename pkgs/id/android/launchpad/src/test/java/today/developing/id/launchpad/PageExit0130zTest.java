package today.developing.id.launchpad;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

import static org.junit.Assert.*;

public final class PageExit0130zTest {
    private static final class FakeHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> evalCallbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;
        int confirmCalls;

        @Override
        public void evaluate(String script, Consumer<String> result) {
            scripts.add(script);
            evalCallbacks.add(result);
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

    @Test
    public void cleanImmediateExitRunsActionOnceAndResetsToIdle() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        assertTrue(exit.isIdle());
        assertTrue(exit.canStartLeave());
        assertTrue(exit.leaveIfIdle(leaves::incrementAndGet));
        assertFalse(exit.leaveIfIdle(leaves::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertTrue(exit.isCurrentGeneration(1));

        host.evalCallbacks.get(0).accept("1");
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());

        // Firing the stale flush timeout after completion must not re-run leave or prompt.
        host.timers.get(0).run();
        assertEquals(1, leaves.get());
        assertEquals(0, host.confirmCalls);
    }

    @Test
    public void pendingFlushPollsUntilCleanAndHonorsCancel() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(0).accept("0");
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        host.timers.get(1).run();
        assertEquals(2, host.scripts.size());
        assertTrue(host.scripts.get(1).contains("window.__launchpadExit"));

        host.evalCallbacks.get(1).accept("1");
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());

        // Cancel invalidates in-flight generation so late clean callback is ignored.
        exit.leave(leaves::incrementAndGet);
        int gen = exit.generation();
        assertTrue(exit.isCurrentGeneration(gen));
        exit.cancel();
        assertFalse(exit.isCurrentGeneration(gen));
        host.evalCallbacks.get(2).accept("1");
        assertEquals(1, leaves.get());
    }

    @Test
    public void dirtyResultPromptsAndHandlesStayVsLeave() {
        FakeHost host = new FakeHost();
        PageExit exit = new PageExit(host);
        AtomicInteger leaves = new AtomicInteger();

        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertFalse(exit.isAwaitingFlush());
        assertEquals(1, host.confirmCalls);

        host.confirmStay.run();
        assertEquals(0, leaves.get());
        assertTrue(exit.isIdle());

        exit.leave(leaves::incrementAndGet);
        host.evalCallbacks.get(1).accept(null);
        assertEquals(2, host.confirmCalls);
        host.confirmLeave.run();
        assertEquals(1, leaves.get());
        assertTrue(exit.isIdle());

        assertTrue(PageExit.isCleanResult("1"));
        assertTrue(PageExit.isPendingResult("0"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertEquals(80, PageExit.maxPollAttempts());
    }
}
