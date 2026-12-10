package dev.peersus.app;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** Reading of streams that the oldest supported Android has: {@code InputStream#readNBytes(int)} is Android 13's. */
final class Streams {
    private Streams() { }

    /** Reads {@code limit} bytes, or fewer when the stream ends first. */
    static byte[] readAtMost(InputStream in, int limit) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.max(1, Math.min(limit, 8192)));
        byte[] buffer = new byte[Math.max(1, Math.min(limit, 8192))];
        int remaining = limit;
        while (remaining > 0) {
            int read = in.read(buffer, 0, Math.min(buffer.length, remaining));
            if (read < 0) break;
            out.write(buffer, 0, read);
            remaining -= read;
        }
        return out.toByteArray();
    }
}
