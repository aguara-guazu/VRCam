package app.vrcam.phone.link

import app.vrcam.phone.space.Pose
import app.vrcam.phone.space.Quat
import app.vrcam.phone.space.V3
import java.nio.BufferUnderflowException
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** How much the phone knows about where it is. */
enum class Tracking { Lost, Turning, Full }

/** The code on the monitor, as the camera of the phone saw it. */
class CodeSeen(
    val timeNs: Long,
    /** The camera, with its right and its up along the rows and columns of the image. */
    val camera: Pose,
    val focalX: Float,
    val focalY: Float,
    val centerX: Float,
    val centerY: Float,
    /** Pixels, x and y: the centers of the finder patterns (top left, top right, bottom left) and of the alignment one, or NaN. */
    val corners: FloatArray,
)

/** What the companion says. */
sealed interface FromCompanion {
    class Pong(val number: Int, val sent: Long, val arrived: Long, val answered: Long) : FromCompanion
    class Event(val json: String) : FromCompanion
    class Video(
        val key: Boolean,
        /** The size or the encoder changed: the decoder starts again. */
        val fresh: Boolean,
        val selfie: Boolean,
        val number: Int,
        /** How the phone was turned, in its own space, when the image was drawn. Nothing if it did not place the camera for it. */
        val turn: Quat?,
        val focalMm: Float,
        val width: Int,
        val height: Int,
        /** H.264, Annex B. */
        val data: ByteArray,
    ) : FromCompanion
    class File(val number: Int, val offset: Int, val total: Int, val data: ByteArray) : FromCompanion
}

/**
 * The messages between the phone and the companion, once decrypted: a byte with
 * the type and the body, with little-endian numbers (see "Link" in
 * `docs/phone-link.md`). The other end is `companion/src/phone/wire.rs`; both
 * are checked against `wire-vectors.txt`.
 */
object Wire {
    private const val POSE = 0x01
    private const val PING = 0x02
    private const val TEXT = 0x03
    private const val CODE = 0x04
    private const val SEEN = 0x05
    private const val PONG = 0x82
    private const val EVENT = 0x83
    private const val VIDEO = 0x90
    private const val FILE = 0x91

    private const val KEY = 1
    private const val CONFIGURATION = 2
    private const val SELFIE = 4
    private const val LOOSE = 8

    private fun start(type: Int, size: Int): ByteBuffer =
        ByteBuffer.allocate(1 + size).order(ByteOrder.LITTLE_ENDIAN).put(type.toByte())

    private fun ByteBuffer.put(v: V3): ByteBuffer = putFloat(v.x.toFloat()).putFloat(v.y.toFloat()).putFloat(v.z.toFloat())

    private fun ByteBuffer.put(q: Quat): ByteBuffer =
        putFloat(q.x.toFloat()).putFloat(q.y.toFloat()).putFloat(q.z.toFloat()).putFloat(q.w.toFloat())

    fun pose(timeNs: Long, tracking: Tracking, pose: Pose, velocity: V3, turning: V3): ByteArray =
        start(POSE, 8 + 1 + 13 * 4).putLong(timeNs).put(tracking.ordinal.toByte())
            .put(pose.at).put(pose.turn).put(velocity).put(turning).array()

    fun ping(number: Int, timeNs: Long): ByteArray = start(PING, 12).putInt(number).putLong(timeNs).array()

    fun text(json: String): ByteArray = byteArrayOf(TEXT.toByte()) + json.toByteArray()

    /** The numbers of the last image that arrived and of the last one that was shown. */
    fun seen(arrived: Int, shown: Int): ByteArray = start(SEEN, 8).putInt(arrived).putInt(shown).array()

    fun code(seen: CodeSeen): ByteArray {
        val out = start(CODE, 8 + 19 * 4).putLong(seen.timeNs).put(seen.camera.at).put(seen.camera.turn)
        out.putFloat(seen.focalX).putFloat(seen.focalY).putFloat(seen.centerX).putFloat(seen.centerY)
        seen.corners.forEach(out::putFloat)
        return out.array()
    }

    /** Nothing if it is not understood: it may come from a newer version. */
    fun decode(message: ByteArray): FromCompanion? {
        if (message.isEmpty()) return null
        val from = ByteBuffer.wrap(message, 1, message.size - 1).order(ByteOrder.LITTLE_ENDIAN)
        fun rest() = ByteArray(from.remaining()).also(from::get)
        return try {
            when (message[0].toInt() and 0xFF) {
                PONG -> FromCompanion.Pong(from.getInt(), from.getLong(), from.getLong(), from.getLong())
                EVENT -> FromCompanion.Event(String(rest()))
                VIDEO -> {
                    val flags = from.get().toInt()
                    fun real() = from.getFloat().toDouble()
                    FromCompanion.Video(
                        key = flags and KEY != 0,
                        fresh = flags and CONFIGURATION != 0,
                        selfie = flags and SELFIE != 0,
                        number = from.getInt(),
                        turn = Quat(real(), real(), real(), real()).normalized().takeIf { flags and LOOSE == 0 },
                        focalMm = from.getFloat(),
                        width = from.getShort().toInt() and 0xFFFF,
                        height = from.getShort().toInt() and 0xFFFF,
                        data = rest(),
                    )
                }
                FILE -> FromCompanion.File(from.getInt(), from.getInt(), from.getInt(), rest())
                else -> null
            }
        } catch (_: BufferUnderflowException) {
            null
        }
    }
}
