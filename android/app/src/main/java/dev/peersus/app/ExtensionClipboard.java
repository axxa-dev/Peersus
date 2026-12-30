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
    /** Pictures waiting for the one before them. More are refused: nothing piles up behind an app that does not answer. */
    private static final int MAXIMUM_PICTURES = 4;
    /** One picture at a time, off the activity thread. The thread ends when there has been none for a while. */
    private static final java.util.concurrent.ThreadPoolExecutor PICTURES = pictures();
    private static java.util.concurrent.ThreadPoolExecutor pictures() {
        java.util.concurrent.ThreadPoolExecutor one = new java.util.concurrent.ThreadPoolExecutor(1, 1, 10,
            java.util.concurrent.TimeUnit.SECONDS, new java.util.concurrent.ArrayBlockingQueue<>(MAXIMUM_PICTURES), task -> {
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
        /** Ends the reading of a picture that waits for another app. */
        final android.os.CancellationSignal reading = new android.os.CancellationSignal();
        /** The picture's work while it waits for its turn: nothing is held for a request that is over. */
        volatile Runnable waiting;
        /** Said when that work is taken away before its turn: the picture was never looked at. */
        volatile Runnable unread;
        Request(long deadline) { this.deadline = deadline; }
        void end() {
            live.set(false);
            Runnable task = waiting;
            Runnable missed = unread;
            if (task != null && PICTURES.remove(task) && missed != null) missed.run();
            // The app that is asked may take its time to hear it.
            Thread telling = new Thread(reading::cancel, "clipboard-cancel");
            telling.setDaemon(true);
            telling.start();
        }
        /** Off the activity thread, when its turn comes. False: too many wait already. */
        boolean later(Runnable task) {
            waiting = task;
            try { PICTURES.execute(task); return true; }
            catch (java.util.concurrent.RejectedExecutionException full) { waiting = null; return false; }
        }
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
        ClipboardAccess.Source source = ClipboardAccess.takePicture();
        if (source == null) return false;
        long stamp = ClipboardAccess.pictureStamp(), before = ClipboardAccess.pictureBefore();
        request.unread = () -> activity.runOnUiThread(() -> ClipboardAccess.pictureFailed(stamp, before));
        boolean taken = request.later(() -> {
            request.waiting = null;
            byte[] png = request.allowed() ? ClipboardPictures.read(source, request.reading) : null;
            boolean given = png != null && request.allowed();
            // Said before the answer: whoever is told that it failed may look again at once.
            if (!given) request.unread.run();
            // Whoever took it out of the table answers for it.
            if (pending.remove(id) != null) pictureAnswered(id, given, given ? png : null, changed);
        });
        if (!taken) { ClipboardAccess.pictureFailed(stamp, before); return false; }
        // Nobody waits past the deadline, and neither does the thread the next picture needs.
        new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(() -> {
            if (pending.remove(id) == request) { request.end(); pictureAnswered(id, false, null, false); }
        }, Math.max(0, request.deadline - SystemClock.elapsedRealtime()));
        return true;
    }

    private void writePicture(long id, Request request, byte[] png) {
        boolean taken = request != null && request.later(() -> {
            request.waiting = null;
            android.content.Context context = ClipboardAccess.context();
            android.net.Uri uri = null;
            try {
                if (context != null && png != null && request.allowed()) uri = ClipboardPictures.keep(context, png);
            } catch (java.io.IOException | RuntimeException full) { uri = null; }
            android.net.Uri kept = uri;
            activity.runOnUiThread(() -> {
                boolean written = kept != null && ClipboardAccess.writePicture(kept, request::allowed);
                if (written) ClipboardPictures.published(kept);
                // The picture before is let go only once it is off the clipboard.
                if (kept != null) new Thread(() -> {
                    if (written) ClipboardPictures.settle(context, kept); else ClipboardPictures.discard(context, kept);
                }, "clipboard-settle").start();
                if (pending.remove(id) != null) answered(id, WRITE_PICTURE, written, null, false);
            });
        });
        if (!taken && pending.remove(id) != null) answered(id, WRITE_PICTURE, false, null, false);
    }

    /** The activity is going away: answer every waiting request so none hangs until its deadline. */
    void destroy() {
        for (Long id : pending.keySet()) {
            Request request = pending.remove(id);
            if (request != null) {
                request.end();
                answered(id, 0, false, null, false);
            }
        }
    }

    void cancel(long id) {
        Request request = pending.remove(id);
        if (request != null) request.end();
    }

    private static native void pictureAnswered(long id, boolean ok, byte[] png, boolean changed);
    private static native void answered(long id, int operation, boolean ok, String text, boolean changed);

    /** Called wherever the platform policy notices a change; only the fact that something changed leaves Java. */
    static void changed() { notifyChanged(); }
    private static native void notifyChanged();
}
