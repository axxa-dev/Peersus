package dev.peersus.app;

import java.io.IOException;

/**
 * The accessibility changes the remote input switch makes, as the shell: the same steps whichever provider runs the commands
 * (Athena's own API, or the shell worker a Shizuku-compatible provider starts). Only two fixed keys and this app's own service are
 * ever touched; consent is asked again before every write.
 */
final class InputRecoveryCommands {
    static final int RECONNECT = 0, ENABLE = 1, DISABLE = 2;
    /** The global flag is off and other services are listed: turning it on would turn them on too. */
    static final int GLOBAL_OFF = 11;

    /** Runs one fixed command as the shell and gives its output; a bounded failure stage otherwise. */
    interface Shell {
        String run(String... command) throws IOException;
    }
    /** Whether the person still allows this change, asked before every write. */
    interface Consent {
        boolean allowed();
    }
    /** A failure stage without text, returned as the operation's result. */
    static final class Step extends IOException {
        final int code;
        Step(int code) { this.code = code; }
    }

    static int run(Shell shell, Consent consent, String component, String user, int operation, java.util.function.BooleanSupplier alive) {
        InputRecoverySettings.Backend backend = new InputRecoverySettings.Backend() {
            public boolean authorized() { return alive.getAsBoolean() && consent.allowed(); }
            public String read() throws IOException {
                String value = setting(shell, user, "enabled_accessibility_services", null).strip();
                return value.equals("null") ? "" : value;
            }
            public void write(String value) throws IOException { setting(shell, user, "enabled_accessibility_services", value); }
            public void awaitDisconnect() throws IOException {
                long until = android.os.SystemClock.elapsedRealtime() + 3000;
                do {
                    String state = shell.run("/system/bin/dumpsys", "accessibility");
                    boolean removed = true;
                    for (String label : new String[]{"Enabled services:{", "Binding services:{", "Crashed services:{"}) {
                        int start = state.indexOf(label);
                        if (start < 0) throw new IOException("Accessibility state unavailable");
                        int end = state.indexOf('\n', start);
                        if (end < 0) end = state.length();
                        if (state.substring(start, end).contains(component)) removed = false;
                    }
                    if (removed) return;
                    try { Thread.sleep(100); }
                    catch (InterruptedException interrupted) {
                        Thread.currentThread().interrupt();
                        throw new IOException("Recovery interrupted");
                    }
                } while (alive.getAsBoolean() && android.os.SystemClock.elapsedRealtime() < until);
                throw new IOException("Android did not unbind the input service");
            }
        };
        try {
            if (operation == DISABLE) return InputRecoverySettings.disable(backend, component).ordinal();
            if (operation == RECONNECT) return InputRecoverySettings.reconnect(backend, component).ordinal();
            int result = InputRecoverySettings.enable(backend, component).ordinal();
            if (result != 0) return result;
            // The global switch also turns on every other listed service: turn it on only when ours is the only one listed.
            String global = setting(shell, user, "accessibility_enabled", null).strip();
            if (!global.equals("1")) {
                if (!backend.read().equals(component)) {
                    InputRecoverySettings.disable(backend, component);
                    return GLOBAL_OFF;
                }
                if (!backend.authorized()) return InputRecoverySettings.Result.NOT_ALLOWED.ordinal();
                setting(shell, user, "accessibility_enabled", "1");
            }
            return 0;
        } catch (Step step) {
            return step.code;
        } catch (IOException | RuntimeException unavailable) {
            return unavailable instanceof IOException ? 3 : unavailable instanceof SecurityException ? 4 : 5;
        }
    }

    /** Read (`value` null) or write one of the two fixed accessibility keys; no caller supplies a key. */
    private static String setting(Shell shell, String user, String key, String value) throws IOException {
        return value == null
            ? shell.run("/system/bin/settings", "--user", user, "get", "secure", key)
            : shell.run("/system/bin/settings", "--user", user, "put", "secure", key, value);
    }

    /** Collects one process bounded in time and size, the same for both providers. */
    static String collect(Process process) throws IOException {
        java.util.concurrent.ScheduledExecutorService deadline = DEADLINES;
        java.util.concurrent.ScheduledFuture<?> kill = deadline.schedule(process::destroy, 2, java.util.concurrent.TimeUnit.SECONDS);
        try {
            byte[] output = Streams.readAtMost(process.getInputStream(), 65538);
            if (!process.waitFor(1500, java.util.concurrent.TimeUnit.MILLISECONDS)) throw new Step(10);
            if (process.exitValue() != 0) throw new Step(20 + Math.min(Math.max(process.exitValue(), 0), 9));
            if (output.length > 65536) throw new IOException("Accessibility configuration too large");
            return new String(output, java.nio.charset.StandardCharsets.UTF_8);
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            throw new IOException("Recovery interrupted");
        } finally {
            kill.cancel(false);
            if (process.isAlive()) process.destroy();
            try { process.getInputStream().close(); } catch (IOException ignored) { }
            try { process.getErrorStream().close(); } catch (IOException ignored) { }
            try { process.getOutputStream().close(); } catch (IOException ignored) { }
        }
    }
    private static final java.util.concurrent.ScheduledThreadPoolExecutor DEADLINES = deadlines();
    private static java.util.concurrent.ScheduledThreadPoolExecutor deadlines() {
        java.util.concurrent.ScheduledThreadPoolExecutor executor = new java.util.concurrent.ScheduledThreadPoolExecutor(1, task -> {
            Thread thread = new Thread(task, "input-recovery-deadline");
            thread.setDaemon(true);
            return thread;
        });
        executor.setRemoveOnCancelPolicy(true);
        return executor;
    }
    private InputRecoveryCommands() { }
}
