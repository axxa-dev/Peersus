package dev.peersus.app;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ContentProvider;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.os.PersistableBundle;
import android.provider.OpenableColumns;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.UUID;

/**
 * A picture on the clipboard is an address that whoever pastes it opens. This gives the one received last such an address: private
 * to the application, read-only, and opened to another app only by the system, for as long as it is on the clipboard.
 */
public final class ClipboardPictures extends ContentProvider {
    /** The application's limits, checked again there. */
    static final int MAX_BYTES = 32 * 1024 * 1024;
    private static final long MAX_PIXELS = 8192L * 6144;
    private static final String TYPE = "image/png", SUFFIX = ".png";
    private static final byte[] PNG = {(byte)0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};

    /** The picture of a clip as an address to open, or null when it holds none, more than one thing, or something sensitive. */
    static Uri of(ClipData clip) {
        if (clip == null || clip.getItemCount() != 1) return null;
        ClipDescription description = clip.getDescription();
        if (description == null || !description.hasMimeType("image/*")) return null;
        PersistableBundle extras = description.getExtras();
        if (extras != null && extras.getBoolean("android.content.extra.IS_SENSITIVE", false)) return null;
        Uri uri = clip.getItemAt(0).getUri();
        return uri != null && ContentResolver.SCHEME_CONTENT.equals(uri.getScheme()) ? uri : null;
    }

    private static String authority(Context context) { return context.getPackageName() + ".clipboard"; }

    /** One this device received: never a copy the person made here. */
    static boolean ours(Context context, Uri uri) { return authority(context).equals(uri.getAuthority()); }

    /** Off the main thread: all of it as PNG, or null when it is not a picture within the limits. */
    static byte[] read(ClipboardAccess.Source source, android.os.CancellationSignal cancel) {
        try (InputStream input = source.open(cancel)) {
            if (input == null) return null;
            // Whoever stands still is let go of by closing what is read from it.
            cancel.setOnCancelListener(() -> { try { input.close(); } catch (IOException closed) { } });
            ByteArrayOutputStream held = new ByteArrayOutputStream();
            byte[] piece = new byte[64 * 1024];
            for (int count; (count = input.read(piece)) >= 0; ) {
                if (cancel.isCanceled() || held.size() + count > MAX_BYTES) return null;
                held.write(piece, 0, count);
            }
            byte[] picture = held.toByteArray();
            if (picture.length >= PNG.length && java.util.Arrays.equals(PNG, java.util.Arrays.copyOf(picture, PNG.length))) return picture;
            // Turned the way its camera held it: a PNG has no word for that.
            Bitmap shown = ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(picture)), (decoder, info, from) -> {
                if ((long)info.getSize().getWidth() * info.getSize().getHeight() > MAX_PIXELS)
                    throw new IllegalArgumentException("Picture too large");
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            });
            held.reset();
            try { return shown.compress(Bitmap.CompressFormat.PNG, 100, held) && held.size() <= MAX_BYTES ? held.toByteArray() : null; }
            finally { shown.recycle(); }
        } catch (Exception | OutOfMemoryError refused) { return null; }
    }

    private static File folder(Context context) { return new File(context.getCacheDir(), "clipboard"); }

    /** Kept and not on the clipboard yet: another one that got there first must not take it away. */
    private static final java.util.Set<String> STAGED = java.util.concurrent.ConcurrentHashMap.newKeySet();

    /** Off the main thread: keeps `png` under a new address. The one before stays until {@link #settle}. */
    static Uri keep(Context context, byte[] png) throws IOException {
        File folder = folder(context);
        if (!folder.isDirectory() && !folder.mkdirs()) throw new IOException();
        File file = new File(folder, UUID.randomUUID() + SUFFIX);
        STAGED.add(file.getName());
        try (FileOutputStream output = new FileOutputStream(file)) { output.write(png); }
        catch (IOException full) { STAGED.remove(file.getName()); file.delete(); throw full; }
        return new Uri.Builder().scheme(ContentResolver.SCHEME_CONTENT).authority(authority(context)).path(file.getName()).build();
    }

    /** One that did not get there. */
    static void discard(Context context, Uri uri) {
        STAGED.remove(uri.getLastPathSegment());
        new File(folder(context), uri.getLastPathSegment()).delete();
    }

    /** The one put on the clipboard last, said in that order: the clean-up after an earlier one may come late. */
    private static volatile String current;

    static void published(Uri uri) { current = uri.getLastPathSegment(); }

    /** Only what is on the clipboard, or on its way there, is kept: everything else goes. */
    static void settle(Context context, Uri kept) {
        if (kept != null) STAGED.remove(kept.getLastPathSegment());
        File[] files = folder(context).listFiles();
        if (files != null) for (File file : files)
            if (!STAGED.contains(file.getName()) && !file.getName().equals(current) && (kept == null || !file.getName().equals(kept.getLastPathSegment()))) file.delete();
    }

    private File file(Uri uri) throws FileNotFoundException {
        String name = uri.getLastPathSegment();
        if (name == null || uri.getPathSegments().size() != 1 || !name.endsWith(SUFFIX)) throw new FileNotFoundException();
        try {
            String id = name.substring(0, name.length() - SUFFIX.length());
            if (!UUID.fromString(id).toString().equals(id)) throw new FileNotFoundException();
        } catch (IllegalArgumentException invented) { throw new FileNotFoundException(); }
        File file = new File(folder(getContext()), name);
        if (!file.isFile()) throw new FileNotFoundException();
        return file;
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return TYPE; }
    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] arguments, String order) {
        try {
            File file = file(uri);
            String[] columns = projection != null ? projection : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
            Object[] row = new Object[columns.length];
            for (int at = 0; at < columns.length; at++) {
                if (OpenableColumns.DISPLAY_NAME.equals(columns[at])) row[at] = "Picture" + SUFFIX;
                else if (OpenableColumns.SIZE.equals(columns[at])) row[at] = file.length();
            }
            MatrixCursor answer = new MatrixCursor(columns, 1);
            answer.addRow(row);
            return answer;
        } catch (FileNotFoundException gone) { return null; }
    }
    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri uri, ContentValues values, String selection, String[] arguments) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri uri, String selection, String[] arguments) { throw new UnsupportedOperationException(); }
}
