package dev.peersus.app;

import android.content.ComponentName;
import android.content.Context;
import android.os.Binder;
import android.os.RemoteException;
import java.io.IOException;

/** Optional shell UserService of a Shizuku-compatible provider. It cannot grant a missing service or target another application's service. */
public final class InputRecoveryUserService extends IInputRecovery.Stub {
    private final int ownerUid;
    private final String component, user;
    public InputRecoveryUserService(Context context) {
        ownerUid = context.getApplicationInfo().uid;
        user = Integer.toString(ownerUid / 100000);
        component = new ComponentName(context, RemoteInput.class).flattenToString();
    }
    @Override public int reconnect(IInputRecoveryConsent consent) { return run(consent, InputRecoveryCommands.RECONNECT); }
    @Override public int enable(IInputRecoveryConsent consent) { return run(consent, InputRecoveryCommands.ENABLE); }
    @Override public int disable(IInputRecoveryConsent consent) { return run(consent, InputRecoveryCommands.DISABLE); }
    private synchronized int run(IInputRecoveryConsent consent, int operation) {
        if (Binder.getCallingUid() != ownerUid || android.os.Process.myUid() != 2000)
            throw new SecurityException("Input recovery requires its owner and a shell provider");
        if (consent == null) return 1;
        java.util.concurrent.atomic.AtomicBoolean alive = new java.util.concurrent.atomic.AtomicBoolean(true);
        android.os.IBinder.DeathRecipient died = () -> alive.set(false);
        try {
            consent.asBinder().linkToDeath(died, 0);
        } catch (RemoteException gone) { return 5; }
        try {
            return InputRecoveryCommands.run(
                command -> {
                    Process process;
                    try { process = new ProcessBuilder(command).redirectErrorStream(true).start(); }
                    catch (IOException unavailable) { throw new InputRecoveryCommands.Step(9); }
                    return InputRecoveryCommands.collect(process);
                },
                () -> {
                    try { return consent.allowed(); }
                    catch (RemoteException unavailable) { return false; }
                },
                component, user, operation, alive::get);
        } finally {
            try { consent.asBinder().unlinkToDeath(died, 0); }
            catch (java.util.NoSuchElementException ignored) { }
        }
    }
    @Override public void destroy() {
        if (Binder.getCallingUid() != ownerUid && Binder.getCallingUid() != android.os.Process.myUid())
            throw new SecurityException();
        System.exit(0);
    }
}
