package dev.peersus.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ComponentName;
import android.content.Context;
import android.content.ServiceConnection;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import rikka.shizuku.Shizuku;

/**
 * Main-thread-only optional source. Granting the provider never grants any peer permission. The listener runs in a worker of the
 * privileged provider: Athena's own user service when Athena is there, otherwise a Shizuku user service (see
 * {@link Privileged}; Stellar is reached through its Shizuku compatibility). A provider that is there but has not
 * allowed this app is asked; the next one is never used in its place.
 */
final class ClipboardProvider {
    private static final int REQUEST = 7241;
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static Context context;
    private static volatile boolean enabled;
    private static boolean wanted, binding;
    private static long generation;
    private static long switchRevision;
    private static long retryAfter;
    private static boolean resolved;
    private static IClipboardSource remote;
    private static Shizuku.UserServiceArgs arguments;
    private static String failure;
    private static ServiceConnection connection;
    /** The provider found by the last look, Athena's API or null (Shizuku); and why a provider that is there cannot be used. */
    private static Privileged.Provider provider;
    private static boolean athenaWorker;
    private static String unusable;
    private static ro.athena.api.Athena.Binding athenaBinding;
    private static final java.util.concurrent.ExecutorService looker =
        java.util.concurrent.Executors.newSingleThreadExecutor(task -> {
            Thread thread = new Thread(task, "clipboard-provider");
            thread.setDaemon(true);
            return thread;
        });
    private static final Privileged.Answers ANSWERS = new Privileged.Answers() {
        @Override public void answered(Privileged.Provider from, int code, boolean allowed) {
            if (code == REQUEST && from == provider) look();
        }
        @Override public void changed() { look(); }
    };
    private static volatile String publishedStatus = "Off. Ordinary clipboard sending requires focus.";
    private static final java.util.concurrent.atomic.AtomicBoolean changeQueued = new java.util.concurrent.atomic.AtomicBoolean();

    static void initialize(Context owner) {
        if (context != null) return;
        context = owner.getApplicationContext();
        enabled = context.getSharedPreferences("clipboard-provider", 0).getBoolean("enabled", false);
        arguments = new Shizuku.UserServiceArgs(new ComponentName(context, ClipboardUserService.class))
            .tag("clipboard-source-v1").version(2).daemon(false).debuggable(false).processNameSuffix("clipboard_source");
        // A compatibility Binder arriving (or dying) says nothing about an active Athena subscription.
        Shizuku.addBinderReceivedListenerSticky(ClipboardProvider::look);
        Shizuku.addBinderDeadListener(ClipboardProvider::look);
        Shizuku.addRequestPermissionResultListener((code, result) -> {
            if (code == REQUEST) look();
        });
        updateStatus();
        look();
    }

    /** Find the provider again, off the main thread (Athena is reached by a blocking call); `then` runs on the main thread. */
    private static void look() { look(null); }
    private static void look(Runnable then) {
        looker.execute(() -> {
            Privileged.Provider found;
            String reason = null;
            try { found = Privileged.choose(context, ANSWERS); }
            catch (IllegalStateException refused) { found = null; reason = refused.getMessage(); }
            Privileged.Provider chosen = found != null && found.athena() != null ? found : null;
            String why = reason;
            main.post(() -> {
                boolean changed = chosen != provider || !java.util.Objects.equals(why, unusable);
                if (changed) retryAfter = 0;
                resolved = true;
                provider = chosen;
                unusable = why;
                // Standing can change on the same connection. Cancel even a pending bind on revocation.
                if ((changed || !granted()) && connection != null) {
                    disconnect();
                    ClipboardAccess.providerChanged(true);
                }
                failure = null;
                if (then != null) then.run();
                else refresh();
                updateStatus();
            });
        });
    }
    private static ro.athena.api.Athena athena() { return provider == null ? null : provider.athena(); }

    static boolean supported() { return true; }

    private static boolean granted() {
        if (!resolved || unusable != null) return false;
        return provider != null ? provider.allowed() : ShellProvider.granted();
    }

    static boolean active() {
        if (!enabled || remote == null) return false;
        if (!granted()) { disconnect(); ClipboardAccess.providerChanged(true); return false; }
        if (!remote.asBinder().isBinderAlive()) { workerLost(); return false; }
        return true;
    }

    static String status() {
        main.post(ClipboardProvider::updateStatus);
        return publishedStatus;
    }

    private static void updateStatus() { publishedStatus = describe(); }

    private static String describe() {
        if (context == null) return "Off";
        if (!resolved) return "Checking the privileged service…";
        if (unusable != null) return unusable;
        ro.athena.api.Athena athena = athena();
        if (athena != null) {
            if (!enabled) return "Off. Ordinary clipboard sending requires focus.";
            if (!granted()) return "Allow Peersus in Athena. Ordinary clipboard sending requires focus.";
            if (failure != null) return failure;
            if (active()) return "On, through Athena. New non-sensitive text and pictures can be sent while the app is unfocused, subject to your per-device permissions.";
            return binding ? "Connecting to Athena…" : "Allowed. Waiting for automatic clipboard synchronization to start.";
        }
        if (!Shizuku.pingBinder()) return "Provider stopped or unavailable. Start Stellar/Shizuku and enable its compatibility mode.";
        try {
            if (Shizuku.getUid() != 2000) return "A shell-mode provider is required; root mode is not used.";
        } catch (RuntimeException unavailable) { return "Provider unavailable"; }
        if (!enabled) return "Off. Ordinary clipboard sending requires focus.";
        if (!granted()) return "Provider permission required or revoked. Ordinary clipboard sending requires focus.";
        if (failure != null) return failure;
        if (active()) return "On, through Shizuku. New non-sensitive text and pictures can be sent while the app is unfocused, subject to your per-device permissions.";
        return binding ? "Connecting to provider…" : "Allowed. Waiting for automatic clipboard synchronization to start.";
    }

    static boolean on() { return enabled; }
    /** The switch: the person's flip is the consent; on may first show the provider's own permission prompt. */
    static void set(Activity owner, boolean value) {
        long revision = ++switchRevision;
        if (!value) { setEnabled(false); return; }
        look(() -> { if (revision == switchRevision) turnOn(owner); });
    }
    /** On, with the provider just found: Athena asks in Athena, otherwise the Shizuku path as before. */
    private static void turnOn(Activity owner) {
        if (unusable != null) {
            android.widget.Toast.makeText(owner, unusable, android.widget.Toast.LENGTH_LONG).show();
            return;
        }
        ro.athena.api.Athena athena = athena();
        if (athena != null) {
            setEnabled(true);
            if (!granted()) try { athena.request(REQUEST); } catch (RemoteException | RuntimeException gone) { look(); }
            return;
        }
        if (!Shizuku.pingBinder()) {
            android.widget.Toast.makeText(owner, "Start Athena or Shizuku first.", android.widget.Toast.LENGTH_LONG).show();
            return;
        }
        try {
            if (Shizuku.isPreV11() || Shizuku.getUid() != 2000) return;
            setEnabled(true);
            if (!granted()) Shizuku.requestPermission(REQUEST); // The provider's own interactive approval is mandatory.
        } catch (RuntimeException unavailable) { setEnabled(false); }
    }
    static void open(Activity owner) {
        if (enabled) {
            AlertDialog.Builder dialog = new AlertDialog.Builder(owner).setTitle("Background clipboard access")
                .setMessage(describe()).setPositiveButton("Turn off", (view, which) -> set(owner, false))
                .setNegativeButton("Close", null);
            dialog.show();
            return;
        }
        new AlertDialog.Builder(owner).setTitle("Optional background clipboard access")
            .setMessage("This lets the app read new clipboard text and pictures from other apps through Athena, or when Athena is not running an already-running shell-mode Shizuku-compatible provider. Only enable it on a device you trust. Sensitive clips, files and oversized ones are excluded. Existing per-device send permissions are still required. You can turn this off here or revoke access in the provider. No root, app-op or system permission is changed automatically.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Continue", (dialog, which) -> set(owner, true)).show();
    }

    private static void setEnabled(boolean value) {
        enabled = value;
        failure = null;
        context.getSharedPreferences("clipboard-provider", 0).edit().putBoolean("enabled", value).apply();
        disconnect();
        ClipboardAccess.providerChanged(true);
        updateStatus();
        if (value) refresh();
    }

    static void observe(boolean value) {
        wanted = value;
        if (!value) disconnect();
        else refresh();
    }

    private static void refresh() {
        if (!enabled || !wanted || binding || remote != null || failure != null || !granted()) return;
        ro.athena.api.Athena athena = athena();
        binding = true;
        athenaWorker = athena != null;
        long epoch = ++generation;
        connection = new ServiceConnection() {
            @Override public void onServiceConnected(ComponentName name, IBinder binder) {
                if (epoch != generation || !binding) return;
                if (!enabled || !wanted || !granted()) { disconnect(); return; }
                binding = false;
                IClipboardSource source = IClipboardSource.Stub.asInterface(binder);
                try {
                    if (!source.start(android.os.Process.myUid() / 100000, new IClipboardChange.Stub() {
                        @Override public void changed() {
                            if (!changeQueued.compareAndSet(false, true)) return;
                            main.post(() -> {
                                changeQueued.set(false);
                                if (epoch == generation && active()) ClipboardAccess.providerChanged(false);
                            });
                        }
                    })) throw new IllegalStateException();
                    remote = source;
                    // A new subscription is a new source boundary: never replay what preceded it.
                    ClipboardAccess.providerChanged(true);
                } catch (RemoteException | RuntimeException unavailable) {
                    failure = "Provider clipboard source unavailable. Ordinary clipboard sending requires focus.";
                    disconnect();
                }
            }
            @Override public void onServiceDisconnected(ComponentName name) {
                if (epoch != generation) return;
                workerLost();
            }
            @Override public void onNullBinding(ComponentName name) {
                // Athena ended the binding before the worker connected (grant lost, worker failed to start).
                if (epoch != generation || !binding) return;
                failure = "The provider could not start the clipboard source. Ordinary clipboard sending requires focus.";
                disconnect();
                updateStatus();
            }
        };
        try {
            if (athena != null) athenaBinding = athena.bindUserService(ClipboardUserService.class, connection);
            else Shizuku.bindUserService(arguments, connection);
        } catch (RemoteException | RuntimeException unavailable) {
            failure = "Provider clipboard source unavailable. Ordinary clipboard sending requires focus.";
            disconnect();
            return;
        }
        main.postDelayed(() -> {
            if (epoch == generation && binding) {
                failure = "Clipboard connection timed out. Check the privileged service in Settings.";
                disconnect();
                updateStatus();
            }
        }, 5000);
    }

    static ClipData read() {
        if (!active()) return null;
        try { return remote.read(); }
        catch (RemoteException | RuntimeException unavailable) {
            workerLost();
            return null;
        }
    }

    static android.os.ParcelFileDescriptor picture() {
        if (!active()) return null;
        try { return remote.picture(); }
        catch (RemoteException | RuntimeException unavailable) {
            workerLost();
            return null;
        }
    }

    /** A worker can die without a provider change. Retry once, never on a failed bind or an explicit stop. */
    private static void workerLost() {
        disconnect();
        long epoch = generation;
        ClipboardAccess.providerChanged(true);
        long now = android.os.SystemClock.elapsedRealtime();
        if (now < retryAfter) {
            failure = "Clipboard service stopped repeatedly. Check the privileged service in Settings.";
            return;
        }
        retryAfter = now + 30_000;
        main.postDelayed(() -> {
            if (epoch == generation && enabled && wanted) look();
        }, 1000);
    }

    private static void disconnect() {
        ++generation;
        IClipboardSource source = remote;
        remote = null;
        ServiceConnection old = connection;
        connection = null;
        binding = false;
        if (source != null) try { source.stop(); } catch (RemoteException | RuntimeException ignored) {}
        ro.athena.api.Athena.Binding bound = athenaBinding;
        athenaBinding = null;
        if (bound != null) try { bound.close(); } catch (RemoteException | RuntimeException ignored) {}
        else if (old != null && !athenaWorker) try { Shizuku.unbindUserService(arguments, old, true); }
        catch (RuntimeException ignored) {}
    }
}
