package dev.peersus.app;

import android.content.ClipData;
import android.content.Context;
import android.net.Uri;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.RemoteException;
import java.io.IOException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;

/** Runs only after the provider's interactive grant. Shell owns both subscription and reads. */
public final class ClipboardUserService extends IClipboardSource.Stub {
    private final int ownerUid;
    private Object clipboard, listener;
    private Class<?> listenerType;
    private IClipboardChange callback;
    private int user;
    private final IBinder.DeathRecipient ownerDied = this::close;

    public ClipboardUserService(Context context) {
        ownerUid = context.getApplicationInfo().uid;
    }

    private void enforceOwner() {
        if (Binder.getCallingUid() != ownerUid || android.os.Process.myUid() != 2000)
            throw new SecurityException("Clipboard source is limited to its owner and shell provider");
    }

    @Override public synchronized boolean start(int requestedUser, IClipboardChange target) {
        enforceOwner();
        close();
        if (target == null || requestedUser != ownerUid / 100000) return false;
        user = requestedUser;
        try {
            IBinder service = (IBinder) Class.forName("android.os.ServiceManager")
                .getMethod("getService", String.class).invoke(null, "clipboard");
            clipboard = Class.forName("android.content.IClipboard$Stub")
                .getMethod("asInterface", IBinder.class).invoke(null, service);
            listenerType = Class.forName("android.content.IOnPrimaryClipChangedListener");
            Binder notifications = new Binder() {
                @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) {
                    if (code == INTERFACE_TRANSACTION) {
                        if (reply != null) reply.writeString("android.content.IOnPrimaryClipChangedListener");
                        return true;
                    }
                    if (code != FIRST_CALL_TRANSACTION) return false;
                    data.enforceInterface("android.content.IOnPrimaryClipChangedListener");
                    if (Binder.getCallingUid() != 1000) return false;
                    synchronized (ClipboardUserService.this) {
                        if (callback != null) try { callback.changed(); }
                        catch (RemoteException dead) { close(); }
                    }
                    return true;
                }
            };
            listener = Proxy.newProxyInstance(listenerType.getClassLoader(), new Class<?>[]{listenerType},
                (proxy, method, args) -> {
                    if (method.getName().equals("asBinder")) return notifications;
                    if (method.getName().equals("toString")) return "Clipboard listener";
                    if (method.getName().equals("hashCode")) return System.identityHashCode(proxy);
                    if (method.getName().equals("equals")) return proxy == args[0];
                    return null;
                });
            callback = target;
            callback.asBinder().linkToDeath(ownerDied, 0);
            call("addPrimaryClipChangedListener", true);
            return true;
        } catch (ReflectiveOperationException | RuntimeException | RemoteException unavailable) {
            close();
            return false;
        }
    }

    /** Resolve only the known 12–16 signatures; never guess transaction numbers. */
    private Object call(String name, boolean withListener) throws ReflectiveOperationException {
        for (Method method : Class.forName("android.content.IClipboard").getMethods()) {
            if (!method.getName().equals(name)) continue;
            Class<?>[] types = method.getParameterTypes();
            int offset = withListener ? 1 : 0;
            if (types.length < offset + 2 || types.length > offset + 4) continue;
            if (withListener && types[0] != listenerType) continue;
            if (types[offset] != String.class) continue;
            Object[] args = new Object[types.length];
            if (withListener) args[0] = listener;
            args[offset] = "com.android.shell";
            int next = offset + 1;
            if (types[next] == String.class) args[next++] = null; // Attribution tag, when present.
            if (next >= types.length || types[next] != int.class) continue;
            args[next++] = user;
            if (next < types.length && types[next] == int.class) args[next++] = 0; // Default physical device.
            if (next != types.length) continue;
            long identity = Binder.clearCallingIdentity();
            try { return method.invoke(clipboard, args); }
            finally { Binder.restoreCallingIdentity(identity); }
        }
        throw new NoSuchMethodException("Unsupported clipboard interface");
    }

    @Override public synchronized ClipData read() {
        enforceOwner();
        if (callback == null || !callback.asBinder().isBinderAlive()) {
            close();
            throw new IllegalStateException("Clipboard source stopped");
        }
        try {
            ClipData clip = (ClipData) call("getPrimaryClip", false);
            // The application applies this same policy and its consent fence again after IPC.
            if (ClipboardAccess.plainText(clip) == null && ClipboardPictures.of(clip) == null) return null;
            Parcel size = Parcel.obtain();
            try {
                clip.writeToParcel(size, 0);
                return size.dataSize() <= 160 * 1024 ? clip : null;
            } finally { size.recycle(); }
        } catch (ReflectiveOperationException | RuntimeException unavailable) {
            close();
            throw new IllegalStateException("Clipboard source unavailable");
        }
    }

    /**
     * The clipboard opened the picture's address to the shell when it was read. This process is no app, so it cannot open one
     * through a resolver: the system's own `content` command does, as the shell, on every version alike.
     */
    @Override public synchronized ParcelFileDescriptor picture(Uri accepted) {
        enforceOwner();
        if (callback == null || !callback.asBinder().isBinderAlive()) return null;
        try {
            Uri uri = ClipboardPictures.of((ClipData) call("getPrimaryClip", false));
            if (uri == null || !uri.equals(accepted)) return null;
            ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
            Process reader;
            try {
                reader = new ProcessBuilder("content", "read", "--user", Integer.toString(user), "--uri", uri.toString())
                    .redirectErrorStream(false).start();
            } catch (IOException refused) {
                pipe[0].close();
                pipe[1].close();
                return null;
            }
            Thread carrying = new Thread(() -> carry(reader, pipe[1]), "clipboard-picture");
            carrying.setDaemon(true);
            carrying.start();
            // An app that never answers holds the command, and with it the thread above: neither outlives the request.
            Thread ending = new Thread(() -> {
                try { if (!reader.waitFor(CARRYING_SECONDS, java.util.concurrent.TimeUnit.SECONDS)) reader.destroyForcibly(); }
                catch (InterruptedException stopped) { reader.destroyForcibly(); }
            }, "clipboard-picture-end");
            ending.setDaemon(true);
            ending.start();
            return pipe[0];
        } catch (ReflectiveOperationException | RuntimeException | IOException unavailable) { return null; }
    }

    /** Longer than the application waits for a picture. */
    private static final int CARRYING_SECONDS = 10;

    /** Ends with the picture, with the limit, or when the application lets go of its end. */
    private static void carry(Process reader, ParcelFileDescriptor to) {
        try (java.io.InputStream from = reader.getInputStream();
             java.io.OutputStream out = new ParcelFileDescriptor.AutoCloseOutputStream(to)) {
            byte[] piece = new byte[64 * 1024];
            long sent = 0;
            for (int count; (count = from.read(piece)) >= 0 && (sent += count) <= ClipboardPictures.MAX_BYTES; ) out.write(piece, 0, count);
        } catch (IOException ended) {
        } finally { reader.destroy(); }
    }

    @Override public synchronized void stop() { enforceOwner(); close(); }

    private synchronized void close() {
        if (clipboard != null && listener != null) try { call("removePrimaryClipChangedListener", true); }
        catch (ReflectiveOperationException | RuntimeException ignored) {}
        if (callback != null) try { callback.asBinder().unlinkToDeath(ownerDied, 0); }
        catch (java.util.NoSuchElementException ignored) {}
        callback = null;
        clipboard = listener = null;
    }

    @Override public void destroy() {
        // Reserved Shizuku lifecycle transaction is sent by its shell process.
        if (Binder.getCallingUid() != android.os.Process.myUid() && Binder.getCallingUid() != ownerUid) throw new SecurityException();
        close();
        System.exit(0);
    }
}
