package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import org.junit.Test;
import static org.junit.Assert.*;

public final class PageExit0449zTest {
    private static final class RecordingHost implements PageExit.Host {
        final List<String> scripts = new ArrayList<>();
        final List<Consumer<String>> callbacks = new ArrayList<>();
        final List<Integer> delays = new ArrayList<>();
        final List<Runnable> timers = new ArrayList<>();
        Runnable confirmLeave;
        Runnable confirmStay;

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
            confirmLeave = leave;
            confirmStay = stay;
        }
    }

    @Test
    public void statusClassificationAndScriptGeneration() {
        assertTrue(PageExit.isCleanResult("1"));
        assertFalse(PageExit.isCleanResult("0"));
        assertTrue(PageExit.isPendingResult("0"));
        assertFalse(PageExit.isPendingResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult("-1"));
        assertTrue(PageExit.isDirtyOrErrorResult(null));
        assertFalse(PageExit.isDirtyOrErrorResult("1"));
        assertFalse(PageExit.isDirtyOrErrorResult("0"));
        assertEquals(PageExit.FLUSH_TIMEOUT_MS / PageExit.POLL_INTERVAL_MS, PageExit.maxPollAttempts());
        assertTrue(PageExit.buildStartScript(7).contains("id:7"));
        assertTrue(PageExit.buildPollScript(7).contains("s.id !== 7"));
    }

    @Test
    public void pollToCleanCompletesActionAndResetsIdle() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger runs = new AtomicInteger();

        assertFalse(exit.leaveIfIdle(null));
        assertTrue(exit.leaveIfIdle(runs::incrementAndGet));
        assertFalse(exit.leaveIfIdle(runs::incrementAndGet));
        assertTrue(exit.isPending());
        assertTrue(exit.isAwaitingFlush());
        assertTrue(exit.isCurrentGeneration(1));

        // Initial evaluation returns pending ("0"), scheduling a 100ms poll.
        host.callbacks.get(0).accept("0");
        assertEquals(2, host.timers.size());
        assertEquals(Integer.valueOf(PageExit.POLL_INTERVAL_MS), host.delays.get(1));

        // Run poll timer and return clean ("1").
        host.timers.get(1).run();
        assertEquals(2, host.callbacks.size());
        host.callbacks.get(1).accept("1");

        assertEquals(1, runs.get());
        assertTrue(exit.isIdle());
        assertFalse(exit.isPending());
        assertTrue(exit.canStartLeave());
    }

    @Test
    public void dirtyResultConfirmsAndCancelIgnoresLateCallbacks() {
        RecordingHost host = new RecordingHost();
        PageExit exit = new PageExit(host);
        AtomicInteger runs = new AtomicInteger();

        exit.leave(runs::incrementAndGet);
        host.callbacks.get(0).accept("-1");
        assertTrue(exit.isConfirming());
        assertNotNull(host.confirmStay);
        host.confirmStay.run();
        assertEquals(0, runs.get());
        assertTrue(exit.isIdle());

        exit.leave(runs::incrementAndGet);
        Consumer<String> stale = host.callbacks.get(1);
        exit.cancel();
        stale.accept("1");
        assertEquals(0, runs.get());
        assertTrue(exit.isIdle());
    }
}
