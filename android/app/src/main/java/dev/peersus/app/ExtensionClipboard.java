package dev.peersus.app;

import android.app.Activity;
import android.os.SystemClock;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Generic clipboard facility for sandboxed extensions, owned by the application process.
 * It names no extension: every decision about when text may be read stays in
 * {@link ClipboardAccess}. Each call runs on the activity thread and answers exactly once,
 * and a call whose caller was cancelled or whose deadline passed never touches the clipboard.
 */
final class ExtensionClipboard {
    static final int READ = 1, OBSERVE = 2, WRITE = 3, RESET = 4, READ_ALL = 5, OBSERVE_ALL = 6, WRITE_PICTURE = 7;
    /** A picture is opened, read and converted within it; text takes a moment. */
    private static final long MAXIMUM_WAIT = 8000;
    /** One picture at a time, off the activity thread. The thread ends when there has been none for a while. */
    private static final java.util.concurrent.ThreadPoolExecutor PICTURES = pictures();
    private static java.util.concurrent.ThreadPoolExecutor pictures() {
        java.util.concurrent.ThreadPoolExecutor one = new java.util.concurrent.ThreadPoolExecutor(1, 1, 10,
            java.util.concurrent.TimeUnit.SECONDS, new java.util.concurrent.LinkedBlockingQueue<>(), task -> {
                Thread thread = new Thread(task, "clipboard-pictures");
                thread.setDaemon(true);
                return thread;
            });
        one.allowCoreThreadTimeOut(true);
        return one;
    }
    private static final int MAXIMUM_PENDING = 8;
    private final Activity activity;
    private final ConcurrentHashMap<Long, Request> pending = new ConcurrentHashMap<>();

    ExtensionClipboard(Activity activity) { this.activity = activity; }

    /** One admitted request: cancellation is visible to the activity thread before it acts. */
    private static final class Request {
        final long deadline;
        final AtomicBoolean live = new AtomicBoolean(true);
        Request(long deadline) { this.deadline = deadline; }
        boolean allowed() { return live.get() && SystemClock.elapsedRealtime() < deadline; }
    }

    /** Admits the request, then runs it on the activity thread; the answer returns through {@link #answered}. */
    void run(long id, long remaining, int operation) { run(id, remaining, operation, null, null); }

    void run(long id, long remaining, int operation, String text, byte[] png) {
        boolean admitted = id > 0 && remaining > 0 && remaining <= MAXIMUM_WAIT
            && pending.size() < MAXIMUM_PENDING
            && pending.putIfAbsent(id, new Request(SystemClock.elapsedRealtime() + remaining)) == null;
        if (!admitted) { answered(id, operation, false, null, false); return; }
        Request request = pending.get(id);
        if (operation == WRITE_PICTURE) { writePicture(id, request, png); return; }
        activity.runOnUiThread(() -> {
            boolean later = false;
            try {
                if (request == null || !request.allowed()) { answered(id, operation, false, null, false); return; }
                switch (operation) {
                    case READ: case READ_ALL: {
                        String value = ClipboardAccess.read(true, operation == READ_ALL);
                        if (later = value == null && readPicture(id, request, operation, false)) break;
                        answered(id, operation, value != null, value, false);
                        break;
                    }
                    case WRITE:
                        answered(id, operation, ClipboardAccess.write(text, request::allowed), null, false);
                        break;
                    case OBSERVE: case OBSERVE_ALL: {
                        String value = ClipboardAccess.read(false, operation == OBSERVE_ALL);
                        if (later = value == null && readPicture(id, request, operation, ClipboardAccess.takeChanged())) break;
                        answered(id, operation, value != null, value, value != null && ClipboardAccess.takeChanged());
                        break;
                    }
                    case RESET:
                        ClipboardAccess.stopAutomatic();
                        answered(id, operation, true, null, false);
                        break;
                    default:
                        answered(id, operation, false, null, false);
                }
            } catch (RuntimeException unavailable) {
                answered(id, operation, false, null, false);
            } finally {
                if (!later) pending.remove(id);
            }
        });
    }

    /** False when the read that was just made found no picture; otherwise the answer comes from the pictures' thread. */
    private boolean readPicture(long id, Request request, int operation, boolean changed) {
        java.util.concurrent.Callable<java.io.InputStream> source = ClipboardAccess.takePicture();
        if (source == null) return false;
        PICTURES.execute(() -> {
            byte[] png = ClipboardPictures.read(source);
            // Whoever took it out of the table answers for it.
            if (pending.remove(id) == null) return;
            boolean given = png != null && request.allowed();
            pictureAnswered(id, given, given ? png : null, changed);
        });
        return true;
    }

    private void writePicture(long id, Request request, byte[] png) {
        PICTURES.execute(() -> {
            android.content.Context context = ClipboardAccess.context();
            android.net.Uri uri = null;
            try {
                if (context != null && png != null && request != null && request.allowed()) uri = ClipboardPictures.keep(context, png);
            } catch (java.io.IOException | RuntimeException full) { uri = null; }
            android.net.Uri kept = uri;
            activity.runOnUiThread(() -> {
                boolean written = kept != null && ClipboardAccess.writePicture(kept, request::allowed);
                // The picture before is let go only once it is off the clipboard.
                if (kept != null) PICTURES.execute(() -> {
                    if (written) ClipboardPictures.settle(context, kept); else ClipboardPictures.discard(context, kept);
                });
                if (pending.remove(id) != null) answered(id, WRITE_PICTURE, written, null, false);
            });
        });
    }

    /** The activity is going away: answer every waiting request so none hangs until its deadline. */
    void destroy() {
        for (Long id : pending.keySet()) {
            Request request = pending.remove(id);
            if (request != null) {
                request.live.set(false);
                answered(id, 0, false, null, false);
            }
        }
    }

    void cancel(long id) {
        Request request = pending.remove(id);
        if (request != null) request.live.set(false);
    }

    private static native void pictureAnswered(long id, boolean ok, byte[] png, boolean changed);
    private static native void answered(long id, int operation, boolean ok, String text, boolean changed);

    /** Called wherever the platform policy notices a change; only the fact that something changed leaves Java. */
    static void changed() { notifyChanged(); }
    private static native void notifyChanged();
}
