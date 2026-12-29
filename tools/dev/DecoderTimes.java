import android.media.ImageReader;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.os.Handler;
import android.os.HandlerThread;
import java.io.DataInputStream;
import java.io.FileInputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * How long the decoder of a phone takes with each way of asking for haste. It runs from
 * adb, without the app and with the screen off (see "Timing the decoder" in README.md).
 */
public final class DecoderTimes {
    public static void main(String[] args) throws Exception {
        android.os.Looper.prepareMainLooper();
        List<byte[]> images = new ArrayList<>();
        try (DataInputStream in = new DataInputStream(new FileInputStream(args[0]))) {
            while (in.available() > 4) {
                byte[] image = new byte[in.readInt()];
                in.readFully(image);
                images.add(image);
            }
        }
        for (MediaCodecInfo info : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (info.isEncoder() || !info.isHardwareAccelerated() || !Arrays.asList(info.getSupportedTypes()).contains("video/avc")) continue;
            for (int fps : new int[] {72, 90}) {
                for (String way : new String[] {"plain", "app", "rate", "vendor", "all"}) {
                    try {
                        System.out.println(info.getName() + " " + fps + "/s " + way + ": " + time(info.getName(), images, fps, way));
                    } catch (Exception e) {
                        System.out.println(info.getName() + " " + way + ": " + e);
                    }
                }
            }
        }
        System.exit(0);
    }

    private static String time(String name, List<byte[]> images, int fps, String way) throws Exception {
        HandlerThread thread = new HandlerThread("images");
        thread.start();
        ImageReader reader = ImageReader.newInstance(1152, 768, android.graphics.ImageFormat.PRIVATE, 4, 0x100L);
        reader.setOnImageAvailableListener(r -> {
            android.media.Image image = r.acquireLatestImage();
            if (image != null) image.close();
        }, new Handler(thread.getLooper()));
        MediaFormat format = MediaFormat.createVideoFormat("video/avc", 1152, 768);
        format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 1152 * 768);
        if (!way.equals("plain")) {
            format.setInteger(MediaFormat.KEY_PRIORITY, 0);
            format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
            format.setInteger(MediaFormat.KEY_OPERATING_RATE, way.equals("rate") || way.equals("all") ? Short.MAX_VALUE : 120);
        }
        if (way.equals("vendor") || way.equals("all")) {
            format.setInteger("vendor.qti-ext-dec-low-latency.enable", 1);
            format.setInteger("vendor.qti-ext-dec-picture-order.enable", 1);
        }
        MediaCodec codec = MediaCodec.createByCodecName(name);
        long[] in = new long[images.size()];
        List<Double> took = new ArrayList<>();
        int held = 0;
        try {
            codec.configure(format, reader.getSurface(), null, 0);
            codec.start();
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            long start = System.nanoTime();
            int next = 0, out = 0;
            while (out < images.size() && System.nanoTime() - start < 6_000_000_000L) {
                if (next < images.size() && System.nanoTime() >= start + next * 1_000_000_000L / fps) {
                    int index = codec.dequeueInputBuffer(0);
                    if (index >= 0) {
                        codec.getInputBuffer(index).put(images.get(next));
                        in[next] = System.nanoTime();
                        codec.queueInputBuffer(index, 0, images.get(next).length, next * 10_000L, 0);
                        next++;
                        held = Math.max(held, next - out);
                    }
                }
                int index = codec.dequeueOutputBuffer(info, 300);
                if (index >= 0) {
                    int n = (int) (info.presentationTimeUs / 10_000);
                    if (n > 20) took.add((System.nanoTime() - in[n]) * 1.0e-6);
                    codec.releaseOutputBuffer(index, true);
                    out++;
                }
            }
        } finally {
            codec.release();
            reader.close();
            thread.quitSafely();
        }
        took.sort(null);
        if (took.isEmpty()) return "nothing came out";
        return String.format(java.util.Locale.ROOT, "%.1f ms, 95%% under %.1f, %d inside at most, %d images", took.get(took.size() / 2), took.get(took.size() * 95 / 100), held, took.size());
    }
}
