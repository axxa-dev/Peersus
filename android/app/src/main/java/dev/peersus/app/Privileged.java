package dev.peersus.app;

import android.content.Context;
import android.os.Looper;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.ReentrantLock;
import ro.athena.api.Athena;

/**
 * Which privileged provider this app uses, in a fixed order: Athena's own API when Athena's service is there; only when it is not,
 * a Shizuku-compatible provider (the caller's own path, {@link #choose} answers null). Stellar is one of those, through its Shizuku
 * compatibility.
 * Reconnecting never requests permission or bypasses a provider that has not allowed this application.
 */
final class Privileged {
    /** A provider that runs commands for this app through Athena's own API. */
    interface Provider {
        /** Its name, as the person sees it in the messages. */
        String name();
        /** The connection to which an explicit permission request belongs. */
        Object connection();
        /** Whether it allows this app now; false when it cannot be asked. */
        boolean allowed();
        /** Ask the person to allow this app; the answer comes to the listener given to {@link #choose}. */
        void request(int code) throws Exception;
        /** One fixed command run with its rights. */
        Process exec(String... command) throws Exception;
        /** Athena's own API, for what only it offers (user services). */
        default Athena athena() { return null; }
    }
    /** What the person answered to a {@link Provider#request}, on the main thread. */
    interface Answers {
        void answered(Provider provider, int code, boolean allowed);
        /** The provider's standing changed, or it came or went: look again. */
        void changed();
    }

    private static final int SHELL_UID = 2000;
    private static volatile Provider athenaProvider;
    // At most one connection/listener. Other callers must not wait indefinitely on a slow Binder.
    private static final ReentrantLock athenaLookup = new ReentrantLock();
    /** Everyone that hears the answers: each feature reads only its own request code. */
    private static final CopyOnWriteArrayList<Answers> answers = new CopyOnWriteArrayList<>();
    private static final Reconnect reconnect = new Reconnect();

    /** One pending retry per outage. A foreground lookup may reconnect before the timer runs. */
    static final class Reconnect {
        private ScheduledFuture<?> pending;
        private int seconds = 1;
        private long generation;

        synchronized void schedule(ScheduledExecutorService worker, Runnable attempt) {
            if (pending != null) return;
            long epoch = ++generation;
            pending = worker.schedule(() -> {
                synchronized (this) {
                    // A dispatched callback may outlive cancellation and a new outage.
                    if (generation != epoch) return;
                    pending = null;
                }
                attempt.run();
            }, seconds, TimeUnit.SECONDS);
            seconds = Math.min(60, seconds * 2);
        }

        synchronized void reset() {
            ++generation;
            if (pending != null) pending.cancel(false);
            pending = null;
            seconds = 1;
        }
    }

    private static boolean needsProvider() {
        return InputRecoveryProvider.on() || ClipboardProvider.on();
    }

    /** Native clients pull the Binder. Unlike the two compatibility APIs there is no server-ready broadcast. */
    private static void retryAthena(Context application) {
        if (!needsProvider()) return;
        reconnect.schedule(looker, () -> {
            if (!needsProvider()) { reconnect.reset(); return; }
            try { athena(application); }
            catch (RuntimeException unavailable) {
                // Only transient connection failures schedule another attempt, never a denied grant.
            }
        });
    }

    private static void lostAthena(Context application, Provider lost) {
        athenaLookup.lock();
        try {
            if (athenaProvider != lost) return;
            athenaProvider = null;
            retryAthena(application);
        } finally { athenaLookup.unlock(); }
        notifyChanged();
    }

    /**
     * The provider to use now, in order; null when Athena is not there, and the Shizuku-compatible provider is next. Blocking:
     * never on the main thread.
     */
    static Provider choose(Context context, Answers listener) {
        if (Looper.myLooper() == Looper.getMainLooper()) throw new IllegalStateException("Providers are reached off the main thread");
        // A caller that asks nothing (a reading) passes no listener.
        if (listener != null) answers.addIfAbsent(listener);
        try {
            return athena(context);
        } catch (IllegalStateException reason) {
            throw reason;
        } catch (RuntimeException failure) {
            throw new IllegalStateException("Cannot verify the privileged service.", failure);
        }
    }

    private static Provider athena(Context context) {
        try {
            // A timeout is not evidence that Athena is absent. Never fall through to another provider.
            if (!athenaLookup.tryLock(1, TimeUnit.SECONDS)) throw new IllegalStateException("Athena could not be reached.");
        } catch (InterruptedException stopped) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Athena could not be reached.", stopped);
        }
        try { return connectAthena(context); }
        finally { athenaLookup.unlock(); }
    }

    private static Provider connectAthena(Context context) {
        if (athenaProvider != null && athenaProvider.athena().service().asBinder().pingBinder()) return athenaProvider;
        athenaProvider = null;
        // Absent, and only then the next provider: Athena not installed, or its privileged service not running. Anything else
        // (another app in its place, a version too old, an unexpected interface, root) stops here with the reason.
        if (context.getPackageManager().resolveContentProvider(Athena.AUTHORITY, 0) == null) return null;
        Context application = context.getApplicationContext();
        Athena connected;
        try { connected = Athena.connect(application); }
        catch (SecurityException untrusted) {
            throw new IllegalStateException("The app answering as Athena is not Athena.");
        } catch (IllegalStateException unreachable) {
            // Only a stopped server permits fallback. A broken or unverified reply is not absence.
            String reason = unreachable.getMessage();
            boolean stopped = "Athena's privileged service is not running: start it in Athena".equals(reason);
            if (stopped || unreachable.getCause() instanceof android.os.RemoteException || "Athena did not answer".equals(reason)) {
                retryAthena(application);
            }
            if (stopped) return null;
            if (reason != null && reason.startsWith("Invalid Athena service version"))
                throw new IllegalStateException("Update Athena and restart its service.");
            throw new IllegalStateException("Athena could not be reached.", unreachable);
        }
        int uid;
        try {
            if (!"ro.athena.api.IAthenaService".equals(connected.service().asBinder().getInterfaceDescriptor()))
                throw new IllegalStateException("The service answering as Athena is not Athena's API.");
            uid = connected.describe().getInt("uid", -1);
        } catch (android.os.RemoteException gone) {
            retryAthena(application);
            throw new IllegalStateException("Athena disconnected.", gone);
        }
        // As for every provider: the shell's rights, never root's. Athena running as root is not used, and not passed over.
        if (uid != SHELL_UID) throw new IllegalStateException("Athena's service runs as root; start it as the shell (root is not used).");
        Provider provider = new Provider() {
            @Override public String name() { return "Athena"; }
            @Override public Object connection() { return connected; }
            @Override public boolean allowed() {
                try { return connected.allowed(); }
                catch (android.os.RemoteException | RuntimeException gone) { return false; }
            }
            @Override public void request(int code) throws Exception { connected.request(code); }
            @Override public Process exec(String... command) throws Exception { return connected.exec(command); }
            @Override public Athena athena() { return connected; }
        };
        try {
            connected.listen(new Athena.Listener() {
                @Override public void standing(long until) {
                    if (athenaProvider == provider) notifyChanged();
                }
                @Override public void answered(int code, boolean allowed) {
                    if (athenaProvider != provider) return;
                    for (Answers each : answers) {
                        if (code == SETTINGS_REQUEST) each.changed();
                        else each.answered(provider, code, allowed);
                    }
                }
            });
            // Watch the service itself, even when no clipboard worker has been bound. Never block a Binder thread.
            connected.service().asBinder().linkToDeath(() -> looker.execute(() -> lostAthena(application, provider)), 0);
        } catch (android.os.RemoteException | RuntimeException gone) {
            if (gone instanceof android.os.RemoteException) retryAthena(application);
            throw new IllegalStateException("Could not attach to Athena.", gone);
        }
        athenaProvider = provider;
        reconnect.reset();
        // The initial standing callback may already have run before listen() returned.
        looker.execute(() -> {
            if (athenaProvider == provider) notifyChanged();
        });
        return provider;
    }

    /** Settings' request code: an answer to it is a change every feature looks at again. */
    private static final int SETTINGS_REQUEST = 7240;
    private static volatile String states = "";
    private static volatile long statesAt = Long.MIN_VALUE / 2;
    private static final ScheduledExecutorService looker =
        java.util.concurrent.Executors.newSingleThreadScheduledExecutor(task -> {
            Thread thread = new Thread(task, "privileged-providers");
            thread.setDaemon(true);
            return thread;
        });
    private static boolean shizukuHeard;
    // A stopped manager can take several seconds to answer. Keep at most one poll and one explicit request queued.
    private static final java.util.concurrent.atomic.AtomicBoolean polling = new java.util.concurrent.atomic.AtomicBoolean();
    private static final java.util.concurrent.atomic.AtomicBoolean requesting = new java.util.concurrent.atomic.AtomicBoolean();

    private static void notifyChanged() {
        for (Answers each : answers) each.changed();
    }

    /**
     * Every provider in order, as Settings shows it: one line each, name, state (`allowed`, `not_allowed`, `not_running`, `update`,
     * `refused`) and `1` for the one in use, tab separated. Never blocks: it gives the last look and starts a new one at most once a
     * second.
     */
    static String states(Context context) {
        long now = android.os.SystemClock.elapsedRealtime();
        if (now - statesAt >= 1000 && polling.compareAndSet(false, true)) {
            Context application = context.getApplicationContext();
            looker.execute(() -> {
                try { states = look(application); }
                finally {
                    statesAt = android.os.SystemClock.elapsedRealtime();
                    polling.set(false);
                }
            });
        }
        return states;
    }

    /** Look for the providers again and ask the one in use for this application's permission when it has not given it. */
    static void requestInUse(Context context) {
        if (!requesting.compareAndSet(false, true)) return;
        Context application = context.getApplicationContext();
        looker.execute(() -> {
            try {
                Provider provider = choose(application, null);
                if (provider != null) {
                    if (!provider.allowed()) provider.request(SETTINGS_REQUEST);
                } else if ("not_allowed".equals(shizukuState())) {
                    listenShizuku();
                    rikka.shizuku.Shizuku.requestPermission(SETTINGS_REQUEST);
                }
                notifyChanged();
            } catch (Exception unavailable) {
                // A failed selection is not permission to ask a lower-priority provider.
            } finally {
                requesting.set(false);
                states = look(application);
            }
        });
    }

    /** An answer to Settings' request, from Shizuku: every feature looks again. */
    private static synchronized void listenShizuku() {
        if (shizukuHeard) return;
        shizukuHeard = true;
        rikka.shizuku.Shizuku.addRequestPermissionResultListener((code, result) -> {
            if (code == SETTINGS_REQUEST) for (Answers each : answers) each.changed();
        });
    }

    private static String look(Context context) {
        String athena = athenaState(context), shizuku = shizukuState();
        String[][] order = {{"Athena", athena}, {"Shizuku", shizuku}};
        StringBuilder lines = new StringBuilder();
        boolean found = false;
        for (String[] provider : order) {
            boolean inUse = !found && !provider[1].equals("not_running");
            found |= inUse;
            lines.append(provider[0]).append('\t').append(provider[1]).append('\t').append(inUse ? "1" : "0").append('\n');
        }
        return lines.toString();
    }

    private static String athenaState(Context context) {
        Provider provider;
        try {
            provider = athena(context);
        } catch (RuntimeException unusable) {
            String reason = unusable.getMessage();
            if (reason != null && reason.startsWith("Update Athena")) return "update";
            return reason != null && reason.contains("runs as root") ? "refused" : "error";
        }
        if (provider == null) return "not_running";
        // Athena says where this app stands: never asked or refused, waiting for the person, allowed until a moment or for good.
        long until;
        try { until = provider.athena().standing(); }
        catch (android.os.RemoteException | RuntimeException gone) { return "error"; }
        if (until == Athena.FOREVER) return "allowed";
        if (until == Athena.WAITING) return "waiting";
        if (until > System.currentTimeMillis()) return "until:" + until;
        return "not_allowed";
    }

    private static String shizukuState() {
        try {
            if (!rikka.shizuku.Shizuku.pingBinder()) return "not_running";
            if (rikka.shizuku.Shizuku.isPreV11()) return "update";
            if (rikka.shizuku.Shizuku.getUid() != SHELL_UID) return "refused";
            return ShellProvider.granted() ? "allowed" : "not_allowed";
        } catch (RuntimeException unavailable) { return "error"; }
    }

    /** One fixed command run by `provider`, collected as the shell worker collects its own. */
    static String run(Provider provider, String... command) throws java.io.IOException {
        Process process;
        try { process = provider.exec(command); }
        catch (Exception unavailable) { throw new InputRecoveryCommands.Step(9); }
        return InputRecoveryCommands.collect(process);
    }

    private Privileged() { }
}
