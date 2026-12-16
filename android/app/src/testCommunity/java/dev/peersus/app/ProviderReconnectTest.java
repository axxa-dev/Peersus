package dev.peersus.app;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** Drive the adapter's real retry policy without a phone, permission changes or sleeps. */
public final class ProviderReconnectTest {
    private static final class Clock extends ScheduledThreadPoolExecutor {
        Runnable next;
        long delay;
        int scheduled;
        Clock() { super(1); }
        @Override public ScheduledFuture<?> schedule(Runnable command, long amount, TimeUnit unit) {
            next = command;
            delay = unit.toSeconds(amount);
            ++scheduled;
            // Return a real cancellable handle. Only the test advances time, by invoking next directly.
            return super.schedule(command, 1, TimeUnit.DAYS);
        }
    }

    private static void check(boolean value) { if (!value) throw new AssertionError(); }

    /** A slow connection cannot prevent a reset or consume the next outage's callback. */
    private static void concurrentReset(Clock clock) throws Exception {
        Privileged.Reconnect retry = new Privileged.Reconnect();
        CountDownLatch started = new CountDownLatch(1), release = new CountDownLatch(1);
        var workers = Executors.newFixedThreadPool(2);
        try {
            retry.schedule(clock, () -> {
                started.countDown();
                try { check(release.await(10, TimeUnit.SECONDS)); }
                catch (InterruptedException interrupted) { throw new AssertionError(interrupted); }
            });
            var slow = workers.submit(clock.next);
            check(started.await(5, TimeUnit.SECONDS));
            int[] attempts = {0};
            workers.submit(() -> {
                synchronized (Privileged.class) {
                    retry.reset();
                    retry.schedule(clock, () -> ++attempts[0]);
                }
            }).get(5, TimeUnit.SECONDS);
            release.countDown();
            slow.get(5, TimeUnit.SECONDS);
            retry.schedule(clock, () -> { throw new AssertionError("duplicate retry"); });
            clock.next.run();
            check(attempts[0] == 1 && clock.delay == 1);
        } finally {
            release.countDown();
            workers.shutdownNow();
        }
    }

    public static void main(String[] args) throws Exception {
        Clock clock = new Clock();
        try {
            Privileged.Reconnect retry = new Privileged.Reconnect();
            int[] attempts = {0};
            Runnable reconnect = () -> ++attempts[0];
            for (int delay : new int[]{1, 2, 4, 8, 16, 32, 60, 60}) {
                retry.schedule(clock, reconnect);
                retry.schedule(clock, reconnect);
                check(clock.delay == delay && clock.scheduled == attempts[0] + 1);
                clock.next.run();
            }
            check(attempts[0] == 8);
            retry.schedule(clock, reconnect);
            Runnable stale = clock.next;
            retry.reset(); // another caller has already attached
            retry.schedule(clock, reconnect); // a separate outage starts at one second again
            check(clock.delay == 1);
            stale.run(); // old callback already dispatched before cancellation
            retry.schedule(clock, reconnect);
            check(attempts[0] == 8 && clock.scheduled == 10);
            clock.next.run();
            check(attempts[0] == 9);
            retry.schedule(clock, reconnect);
            retry.reset();
            clock.next.run();
            check(attempts[0] == 9);
            concurrentReset(clock);
        } finally {
            clock.shutdownNow();
        }
    }
}
