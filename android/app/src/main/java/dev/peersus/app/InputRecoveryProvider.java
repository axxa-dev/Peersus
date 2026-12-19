package dev.peersus.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.database.ContentObserver;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.widget.Toast;
import rikka.shizuku.Shizuku;

/**
 * The remote input switch: on turns this app's own accessibility service on through the privileged provider, in order Athena's
 * own API, then an already-running shell-mode Shizuku-compatible provider (see {@link Privileged}), and keeps it
 * connected; off turns it off. Only this app's service is ever touched. Turning it off in Android's own settings
 * while the app runs is the person's choice and turns the switch off; it is never undone.
 */
final class InputRecoveryProvider {
    /** Said where remote control is asked for before the person agreed to it (see {@link InputConsent}). */
    static final String UNAGREED = "Open Settings in Peersus on this phone, then Remote input accessibility, and agree to remote control before a paired device can control this phone";
    private static volatile boolean agreed;
    static final String MISSING = "Turn on Peersus remote control in the phone's accessibility settings to let a paired device control this phone";
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static final int REQUEST = 7242;
    private static final int RECONNECT = InputRecoveryCommands.RECONNECT, ENABLE = InputRecoveryCommands.ENABLE,
        DISABLE = InputRecoveryCommands.DISABLE;
    private static Context context;
    private static volatile boolean enabled;
    private static volatile boolean wanted;
    private static volatile long generation;
    /** A repair temporarily removes the service. Check the final setting, not that intermediate write. */
    private static boolean settingsChanged;
    private static boolean busy;
    private static int pending = -1;
    private static long attemptedAt = -30000;
    private static long switchRevision;
    /** The agreement is asked for by itself once while the application runs; after a refusal only the person's own press asks again. */
    private static boolean asked;
    /** A provider change during a bounded repair is handled once that repair has finished. */
    private static boolean recheck;
    /** Only the explicit switch action may ask for a new grant. */
    private static Object providerAsked;
    private static final Privileged.Answers ANSWERS = new Privileged.Answers() {
        @Override public void answered(Privileged.Provider provider, int code, boolean allowed) {
            if (code != REQUEST || busy || !enabled || provider.connection() != providerAsked) return;
            providerAsked = null;
            if (!allowed) status = provider.name() + " does not allow Peersus; allow it there to keep remote control on.";
            else request();
        }
        @Override public void changed() {
            main.post(() -> {
                if (!enabled) return;
                if (busy) recheck = true;
                else request();
            });
        }
    };
    private static Shizuku.UserServiceArgs arguments;
    private static ServiceConnection connection;
    private static volatile String status = "Off";
    private static final java.util.concurrent.ExecutorService worker =
        java.util.concurrent.Executors.newSingleThreadExecutor(task -> {
            Thread thread = new Thread(task, "input-recovery");
            thread.setDaemon(true);
            return thread;
        });

    static String status() {
        String connection = RemoteInput.connected() ? "Connected." : "Not connected.";
        if (context != null && !agreed(context) && (enabled || RemoteInput.connected()))
            return "Waiting for your agreement. Open this to read what remote control does and agree. " + connection;
        if (!enabled) return "Off. " + connection + " Turn on to let paired devices you allowed control this phone.";
        String note = wanted ? "" : " No device is allowed to control this phone yet.";
        return status + " " + connection + note;
    }
    /** What the switch shows. A service that is on in Android but not agreed to is not used, so it is not shown as on. */
    static boolean on() { return enabled && context != null && agreed(context); }

    /** Whether the person agreed to remote control through the accessibility service. Any thread. */
    static boolean agreed(Context owner) {
        if (!agreed) agreed = owner.getApplicationContext().getSharedPreferences("input-recovery", 0).getBoolean("agreed", false);
        return agreed;
    }

    /**
     * Run {@code then} once the person agreed to what the accessibility service does: at once when they did before, otherwise
     * after they read the application's own words and agree. Refusing or leaving runs nothing and asks again next time.
     */
    private static void withAgreement(Activity owner, Runnable then) {
        InputConsent.require(new InputConsent.Store() {
            @Override public boolean agreed() { return InputRecoveryProvider.agreed(owner); }
            @Override public void agree() {
                agreed = true;
                owner.getApplicationContext().getSharedPreferences("input-recovery", 0).edit().putBoolean("agreed", true).apply();
            }
        }, accepted -> {
            Context words = AppLanguage.context(owner);
            AlertDialog.Builder dialog = new AlertDialog.Builder(owner);
            // The system's own title is cut after two lines; what the service is used for has to be read whole.
            android.widget.TextView title = new android.widget.TextView(dialog.getContext());
            title.setText(words.getString(R.string.remote_input_consent_title));
            title.setTextAppearance(android.R.style.TextAppearance_DeviceDefault_DialogWindowTitle);
            int edge = Math.round(24 * owner.getResources().getDisplayMetrics().density);
            title.setPadding(edge, edge, edge, 0);
            dialog.setCustomTitle(title)
                .setMessage(words.getString(R.string.remote_input_consent_body))
                .setNegativeButton(words.getString(R.string.remote_input_consent_decline), null)
                .setPositiveButton(words.getString(R.string.remote_input_consent_agree), (shown, which) -> accepted.run())
                .show();
        }, then);
    }

    /** The switch. On first asks for the person's agreement, then may show the provider's own permission prompt. */
    static void set(Activity owner, boolean value) {
        if (context == null) initialize(owner);
        main.post(() -> {
            long revision = ++switchRevision;
            if (!value) {
                save(false);
                status = "Off";
                withProvider(provider -> {
                    if (provider != null) runWith(provider, DISABLE);
                    else run(DISABLE);
                }, message -> status = "Off. Turn it off in Android settings too: " + message);
                return;
            }
            // Athena before Shizuku; asked on the worker, it is not reached on the main thread.
            withAgreement(owner, () -> withProvider(provider -> {
                if (revision != switchRevision) return;
                if (provider != null) {
                    save(true);
                    attemptedAt = -30000;
                    if (provider.allowed()) {
                        request();
                    } else {
                        providerAsked = provider.connection();
                        status = "Waiting for " + provider.name() + "'s permission…";
                        try { provider.request(REQUEST); }
                        catch (Exception gone) { status = provider.name() + " went away."; }
                    }
                } else shizukuOn(owner);
            }, message -> toast(owner, message)));
        });
    }
    private static void shizukuOn(Activity owner) {
        if (!Shizuku.pingBinder()) {
            toast(owner, "Start Athena or Shizuku first.");
            return;
        }
        try {
            if (Shizuku.isPreV11() || Shizuku.getUid() != 2000) {
                toast(owner, "A shell-mode provider is required; root mode is not used.");
                return;
            }
        } catch (RuntimeException unavailable) { toast(owner, "Provider unavailable."); return; }
        save(true);
        attemptedAt = -30000;
        if (ShellProvider.granted()) request();
        else {
            status = "Waiting for the provider's permission…";
            try { Shizuku.requestPermission(REQUEST); }
            catch (RuntimeException unavailable) { save(false); status = "Provider unavailable."; }
        }
    }
    /**
     * Runs `then` on the main thread with the provider to use (null: Athena is not there, Shizuku is next), or
     * `unusable` with the reason a provider that is there cannot be used.
     */
    private static void withProvider(java.util.function.Consumer<Privileged.Provider> then,
                                     java.util.function.Consumer<String> unusable) {
        worker.execute(() -> {
            Privileged.Provider provider;
            try { provider = Privileged.choose(context, ANSWERS); }
            catch (IllegalStateException refused) {
                String message = refused.getMessage();
                main.post(() -> unusable.accept(message));
                return;
            }
            main.post(() -> then.accept(provider));
        });
    }
    /** The window in front, if any: the words are shown there even when the background service passed the change on. */
    private static java.lang.ref.WeakReference<Activity> inFront = new java.lang.ref.WeakReference<>(null);

    static void wanted(Context owner, boolean value) {
        if (context == null) initialize(owner);
        wanted = value;
        if (!value) main.post(() -> asked = false);
        else if (owner instanceof Activity) ask((Activity) owner);
        else main.post(() -> {
            Activity front = inFront.get();
            if (front != null) ask(front);
        });
    }
    static void resumed(Activity owner) {
        main.post(() -> inFront = new java.lang.ref.WeakReference<>(owner));
        request();
        ask(owner);
    }
    static void paused(Activity owner) {
        main.post(() -> { if (inFront.get() == owner) inFront = new java.lang.ref.WeakReference<>(null); });
    }

    /**
     * Where a device is allowed to control this phone and the person has not agreed to what the service does, the words are
     * shown by themselves, in the window the person is using: they are not left to be found in Settings. Agreeing goes on to
     * turning the service on.
     */
    private static void ask(Activity owner) {
        main.post(() -> {
            // Only the window that is in front now: a request queued for one that has since gone behind waits for
            // the next window to come to the front, which asks again.
            if (!wanted || asked || inFront.get() != owner || agreed(owner) || owner.isFinishing() || owner.isDestroyed()) return;
            asked = true;
            withAgreement(owner, () -> {
                request();
                if (!RemoteInput.connected()) details(owner);
            });
        });
    }

    static void initialize(Context owner) {
        Context application = owner.getApplicationContext();
        main.post(() -> {
            if (context != null) return;
            context = application;
            enabled = context.getSharedPreferences("input-recovery", 0).getBoolean("enabled", false);
            long installed;
            try { installed = context.getPackageManager().getPackageInfo(context.getPackageName(), 0).lastUpdateTime; }
            catch (PackageManager.NameNotFoundException unavailable) { installed = 0; }
            // The provider may keep a worker alive across app updates; a per-install tag never reaches stale code.
            arguments = new Shizuku.UserServiceArgs(new ComponentName(context, InputRecoveryUserService.class))
                .tag("input-recovery-" + installed).version(4).daemon(false).debuggable(false).processNameSuffix("input_recovery");
            context.getContentResolver().registerContentObserver(
                Settings.Secure.getUriFor(Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES), false,
                new ContentObserver(main) {
                    @Override public void onChange(boolean selfChange) {
                        if (busy) settingsChanged = true;
                        else followAndroidSetting();
                    }
                });
            Shizuku.addBinderReceivedListenerSticky(ANSWERS::changed);
            // Only a change the Shizuku-compatible provider is making ends with it; one Athena makes is its own.
            Shizuku.addBinderDeadListener(() -> main.post(() -> {
                if (connection != null) finish("Provider stopped. Start Athena or Shizuku to keep it connected.");
            }));
            Shizuku.addRequestPermissionResultListener((code, result) -> {
                if (code != REQUEST) return;
                main.post(() -> {
                    if (!enabled) return;
                    if (result != PackageManager.PERMISSION_GRANTED) status = "The provider does not allow Peersus; allow it there to keep remote control on.";
                    else request();
                });
            });
            request();
            // Register for service changes even when this switch is off. Attachment never asks for permission.
            worker.execute(() -> {
                try { Privileged.choose(context, ANSWERS); }
                catch (IllegalStateException unusable) { /* Said by Settings' list of providers. */ }
            });
        });
    }

    /** Keep a switched-on service on and connected; event driven, at most one bounded repair at a time. */
    static void request() {
        main.post(() -> {
            if (context == null || !enabled || busy || !agreed(context)) return;
            withProvider(provider -> {
                if (!enabled || busy) return;
                if (provider != null) keepWith(provider);
                else keepWithShizuku();
            }, message -> status = message);
        });
    }
    /** Automatic recovery uses the live grant only. A server restart is not a request from the person. */
    private static void keepWith(Privileged.Provider provider) {
        if (!provider.allowed()) {
            status = "Allow Peersus in " + provider.name() + " to keep remote control on.";
            return;
        }
        maintain(operation -> runWith(provider, operation));
    }

    private static void maintain(java.util.function.IntConsumer repair) {
        // Android removes the service of a stopped app; the switch is still on, so it is put back.
        if (!RemoteInput.approved(context)) { repair.accept(ENABLE); return; }
        if (RemoteInput.connected()) { status = "On."; return; }
        if (SystemClock.elapsedRealtime() - attemptedAt < 30000) return;
        attemptedAt = SystemClock.elapsedRealtime();
        repair.accept(RECONNECT);
    }
    /** One change made by Athena, consent asked again before every write. */
    private static void runWith(Privileged.Provider provider, int operation) {
        if (busy) { pending = operation; return; }
        if (!provider.allowed()) {
            if (operation == DISABLE) status = "Off. Turn it off in Android settings too: " + provider.name() + " does not allow Peersus.";
            return;
        }
        busy = true;
        status = operation == DISABLE ? "Turning off…" : operation == ENABLE ? "Turning on…" : "Reconnecting…";
        long epoch = ++generation;
        String component = new ComponentName(context, RemoteInput.class).flattenToString();
        String user = Integer.toString(context.getApplicationInfo().uid / 100000);
        worker.execute(() -> {
            int outcome = InputRecoveryCommands.run(
                command -> Privileged.run(provider, command),
                () -> epoch == generation && (operation == DISABLE ? !enabled : enabled) && provider.allowed(),
                component, user, operation, () -> epoch == generation);
            main.post(() -> completed(epoch, operation, outcome));
        });
        main.postDelayed(() -> { if (epoch == generation) finish("Timed out."); }, 15000);
    }
    private static void keepWithShizuku() {
        if (!Shizuku.pingBinder()) { status = "Start Athena or Shizuku to keep it connected."; return; }
        if (!ShellProvider.granted()) {
            status = "Allow Peersus in Shizuku to keep remote control on.";
            return;
        }
        maintain(InputRecoveryProvider::run);
    }

    private static void run(int operation) {
        if (busy) { pending = operation; return; }
        if (!ShellProvider.granted()) { if (operation == DISABLE) status = "Off. Turn it off in Android settings too: the provider is unavailable."; return; }
        busy = true;
        status = operation == DISABLE ? "Turning off…" : operation == ENABLE ? "Turning on…" : "Reconnecting…";
        long epoch = ++generation;
        connection = new ServiceConnection() {
            @Override public void onServiceConnected(ComponentName name, IBinder binder) {
                if (epoch != generation) return;
                IInputRecovery recovery = IInputRecovery.Stub.asInterface(binder);
                worker.execute(() -> {
                    int result;
                    try {
                        IInputRecoveryConsent consent = new IInputRecoveryConsent.Stub() {
                            @Override public boolean allowed() {
                                return epoch == generation && (operation == DISABLE ? !enabled : enabled) && ShellProvider.granted();
                            }
                        };
                        result = operation == ENABLE ? recovery.enable(consent)
                            : operation == DISABLE ? recovery.disable(consent) : recovery.reconnect(consent);
                    } catch (android.os.RemoteException | RuntimeException unavailable) { result = 7; }
                    int outcome = result;
                    main.post(() -> completed(epoch, operation, outcome));
                });
            }
            @Override public void onServiceDisconnected(ComponentName name) {
                if (epoch == generation) finish("Provider disconnected.");
            }
        };
        try {
            Shizuku.bindUserService(arguments, connection);
            main.postDelayed(() -> { if (epoch == generation) finish("Timed out."); }, 15000);
        } catch (RuntimeException unavailable) { finish("Provider unavailable."); }
    }

    /** What one change ended with, whichever provider made it. */
    private static void completed(long epoch, int operation, int outcome) {
        if (epoch != generation) return;
        if (operation == DISABLE) { finish(outcome == 0 ? "Off" : "Could not turn it off (" + outcome + ")."); return; }
        if (outcome == InputRecoveryCommands.GLOBAL_OFF) {
            save(false);
            finish("Android accessibility is off for other services too; turn it on once in Android settings.");
            return;
        }
        if (outcome != 0) { finish("Could not turn it on (" + outcome + ")."); return; }
        // A settings write is not evidence of a connected service.
        main.postDelayed(() -> {
            if (epoch == generation) finish(RemoteInput.connected() ? "On." : "Turned on; waiting for Android to connect it.");
        }, 2500);
    }

    private static void followAndroidSetting() {
        if (enabled && !RemoteInput.approved(context)) {
            save(false);
            status = "Turned off in Android settings.";
        }
    }

    private static void finish(String message) {
        ++generation;
        busy = false;
        status = message;
        if (settingsChanged) {
            settingsChanged = false;
            followAndroidSetting();
        }
        ServiceConnection previous = connection;
        connection = null;
        if (previous != null) try { Shizuku.unbindUserService(arguments, previous, true); }
        catch (RuntimeException unavailable) { /* Provider death already ends its isolated worker. */ }
        if (pending >= 0) {
            int next = pending;
            pending = -1;
            withProvider(provider -> {
                if (provider != null) runWith(provider, next);
                else run(next);
            }, reason -> status = reason);
        } else if (recheck) {
            recheck = false;
            request();
        }
    }
    private static void save(boolean value) {
        enabled = value;
        if (!value) {
            providerAsked = null;
            recheck = false;
        }
        context.getSharedPreferences("input-recovery", 0).edit().putBoolean("enabled", value).apply();
    }
    private static void toast(Activity owner, String message) {
        status = message;
        Toast.makeText(owner, message, Toast.LENGTH_LONG).show();
    }
    /** The person's agreement first; then details and the way to Android's own settings. */
    static void open(Activity owner) {
        if (context == null) initialize(owner);
        main.post(() -> withAgreement(owner, () -> { request(); details(owner); }));
    }
    private static void details(Activity owner) {
        new AlertDialog.Builder(owner).setTitle("Remote control of this phone")
            .setMessage(status() + "\n\nThe switch turns this app's accessibility service on or off through Athena, or through a Shizuku-compatible provider when Athena is not running, and keeps it connected after the app restarts. Other services are not changed. Turning it off in Android settings also turns the switch off.")
            .setNeutralButton("Android settings", (dialog, which) -> owner.startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)))
            .setPositiveButton("Close", null).show();
    }
    /** The privileged providers as Settings shows them (see {@link Privileged#states}). */
    static String providers(Context owner) {
        if (context == null) initialize(owner);
        return Privileged.states(owner.getApplicationContext());
    }
    /** Settings' one button: look for the providers again; the one in use is asked for permission when it has not given it. */
    static void requestProviders(Context owner) {
        if (context == null) initialize(owner);
        Privileged.requestInUse(owner.getApplicationContext());
    }
    private InputRecoveryProvider() { }
}
