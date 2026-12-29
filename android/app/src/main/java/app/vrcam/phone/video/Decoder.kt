package app.vrcam.phone.video

import android.media.MediaCodec
import android.media.MediaCodecInfo.CodecCapabilities
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.util.Log
import android.view.Surface
import app.vrcam.phone.link.FromCompanion
import java.nio.ByteBuffer

/**
 * Turns the video into images, with the decoder of the phone, as soon as they
 * arrive. After a loss it waits for an image that stands on its own.
 */
class Decoder(
    private val surface: Surface,
    /** An image is on its way to the surface with that time, in microseconds. */
    private val onImage: (timeUs: Long, video: FromCompanion.Video) -> Unit,
    /** The numbers of the last image that arrived and of the last one that left, shown or not. */
    private val onSeen: (arrived: Int, shown: Int) -> Unit,
    private val wantKey: () -> Unit,
) {
    private val thread = HandlerThread("decoder", Process.THREAD_PRIORITY_DISPLAY).also { it.start() }
    private val handler = Handler(thread.looper)
    private var codec: MediaCodec? = null
    private var made: List<ByteArray>? = null
    private val free = ArrayDeque<Int>()
    private val waiting = ArrayDeque<FromCompanion.Video>()
    private var whole = false
    private var time = 0L
    private var askedAt = 0L

    /** Inside the decoder: the time and the number of each one. */
    private val inside = ArrayDeque<Pair<Long, Int>>()
    private var arrived = 0
    private var shown: Int? = null

    fun push(video: FromCompanion.Video) {
        handler.post { take(video) }
    }

    fun close() {
        handler.post {
            drop()
            thread.quitSafely()
        }
        thread.join(1000)
    }

    private fun take(video: FromCompanion.Video) {
        arrived = video.number
        if (shown == null) shown = arrived - 1
        decode(video)
        tell()
    }

    private fun tell() {
        // What was left aside is not going to be seen.
        if (inside.isEmpty() && waiting.isEmpty()) shown = arrived
        shown?.let { onSeen(arrived, it) }
    }

    private fun decode(video: FromCompanion.Video) {
        if (video.key) {
            val header = H264.header(video.data)
            if (header != null && (codec == null || made?.zip(header)?.all { (a, b) -> a.contentEquals(b) } != true)) {
                drop()
                start(video, header)
            }
            whole = codec != null
            waiting.clear()
        }
        if (!whole) return ask()
        if (waiting.size >= MOST_WAITING) {
            // It does not keep up: late images are of no use.
            whole = false
            waiting.clear()
            return ask()
        }
        waiting.addLast(video)
        feed()
    }

    private fun ask() {
        val now = System.nanoTime()
        if (now - askedAt < 300_000_000L) return
        askedAt = now
        wantKey()
    }

    private fun feed() {
        val codec = codec ?: return
        while (free.isNotEmpty() && waiting.isNotEmpty()) {
            val video = waiting.removeFirst()
            val index = free.removeFirst()
            try {
                val buffer = codec.getInputBuffer(index) ?: return
                if (buffer.capacity() < video.data.size) {
                    free.addFirst(index)
                    whole = false
                    return ask()
                }
                buffer.clear()
                buffer.put(video.data)
                time += 10_000
                onImage(time, video)
                codec.queueInputBuffer(index, 0, video.data.size, time, 0)
                inside.addLast(time to video.number)
            } catch (e: IllegalStateException) {
                return failed(e)
            }
        }
    }

    private fun failed(e: Exception) {
        Log.w("VRCam", "decoder: $e")
        drop()
        ask()
    }

    private fun drop() {
        val codec = codec
        this.codec = null
        made = null
        whole = false
        free.clear()
        waiting.clear()
        inside.clear()
        codec?.release()
    }

    private fun start(video: FromCompanion.Video, header: List<ByteArray>) {
        fun format(plain: Boolean) = MediaFormat.createVideoFormat(TYPE, video.width, video.height).apply {
            setByteBuffer("csd-0", ByteBuffer.wrap(header[0]))
            setByteBuffer("csd-1", ByteBuffer.wrap(header[1]))
            setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, video.width * video.height)
            setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
            setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
            setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
            if (plain) return@apply
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_OPERATING_RATE, 120)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        }
        // First asking for the least delay; not every decoder takes that well.
        for (plain in listOf(false, true)) {
            val codec = quick()?.let(MediaCodec::createByCodecName) ?: MediaCodec.createDecoderByType(TYPE)
            try {
                codec.setCallback(Events(codec), handler)
                codec.configure(format(plain), surface, null, 0)
                codec.start()
                this.codec = codec
                made = header
                return
            } catch (e: MediaCodec.CodecException) {
                Log.w("VRCam", "decoder ${codec.name}: $e")
                codec.release()
            } catch (e: IllegalStateException) {
                Log.w("VRCam", "decoder ${codec.name}: $e")
                codec.release()
            } catch (e: IllegalArgumentException) {
                Log.w("VRCam", "decoder ${codec.name}: $e")
                codec.release()
            }
        }
    }

    /** A decoder made to answer soon, if the phone says it has one. */
    private fun quick(): String? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        return MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.firstOrNull { info ->
            !info.isEncoder && info.isHardwareAccelerated && TYPE in info.supportedTypes &&
                info.getCapabilitiesForType(TYPE).isFeatureSupported(CodecCapabilities.FEATURE_LowLatency)
        }?.name
    }

    private inner class Events(private val from: MediaCodec) : MediaCodec.Callback() {
        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {
            if (from !== this@Decoder.codec) return
            free.addLast(index)
            feed()
        }

        override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            if (from !== this@Decoder.codec) return
            try {
                codec.releaseOutputBuffer(index, true)
            } catch (e: IllegalStateException) {
                return failed(e)
            }
            while (inside.isNotEmpty() && inside.first().first <= info.presentationTimeUs) shown = inside.removeFirst().second
            tell()
        }

        override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
            if (from === this@Decoder.codec) failed(e)
        }

        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit
    }

    private companion object {
        const val TYPE = MediaFormat.MIMETYPE_VIDEO_AVC
        const val MOST_WAITING = 6
    }
}
