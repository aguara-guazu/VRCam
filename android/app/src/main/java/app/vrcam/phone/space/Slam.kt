package app.vrcam.phone.space

import app.vrcam.phone.link.Tracking
import java.io.Closeable
import java.io.File
import java.nio.ByteBuffer
import kotlin.math.sqrt

/** The calls to the tracking engine: see `slam/src/jni.rs`. */
internal object SlamNative {
    /** Not every phone can use it: some old ones have another kind of processor. */
    val present = try {
        System.loadLibrary("vrcam_slam")
        true
    } catch (_: UnsatisfiedLinkError) {
        false
    }

    @JvmStatic external fun open(facts: DoubleArray): Long
    @JvmStatic external fun load(map: ByteArray, fresh: Boolean): Long
    @JvmStatic external fun close(engine: Long)
    @JvmStatic external fun gyro(engine: Long, time: Long, x: Double, y: Double, z: Double)
    @JvmStatic external fun accel(engine: Long, time: Long, x: Double, y: Double, z: Double)
    @JvmStatic external fun image(engine: Long, time: Long, open: Long, pixels: ByteBuffer, stride: Int, width: Int, height: Int, out: DoubleArray): Boolean
    @JvmStatic external fun at(engine: Long, time: Long, out: DoubleArray): Boolean
    @JvmStatic external fun straight(engine: Long, width: Int, pixel: DoubleArray, plain: DoubleArray): Boolean
    @JvmStatic external fun cloud(engine: Long, lens: FloatArray): IntArray?
    @JvmStatic external fun finish(engine: Long)
    @JvmStatic external fun keep(engine: Long)
    @JvmStatic external fun kept(engine: Long): ByteArray?
    @JvmStatic external fun record(engine: Long, path: ByteArray?): Boolean
    @JvmStatic external fun note(engine: Long, text: ByteArray)
}

/** What a phone says of one of its cameras, for the engine. */
class LensFacts(
    val width: Int,
    val height: Int,
    /** In pixels of an image of that size. */
    val focalX: Double,
    val focalY: Double,
    val centerX: Double,
    val centerY: Double,
    /** Degrees the image has to be turned to the right to be seen upright. */
    val degrees: Int,
    /** Where it is from the motion sensors, along their axes, in meters. */
    val x: Double,
    val y: Double,
    val z: Double,
    /** Seconds from its first row to the last one. */
    val sweep: Double,
)

/**
 * The tracking engine (`slam/`), in the axes of the rest of the app. Each of its
 * parts can be used from another thread.
 */
class Slam private constructor(private val engine: Long, private val axes: Axes) : Closeable {
    enum class Stage {
        /** It has to be still for a moment to begin. */
        Waiting,

        /** Still, and ready to move. */
        Resting,

        /** Moving, but it is not known yet how large things are. */
        Starting,
        Moving,

        /** There is a map, but not where in it the phone is. */
        Lost,
    }

    /** What came out of an image. */
    class Seen(
        val stage: Stage,
        /** How many places it has begun to know: the phone is in the last one. */
        val places: Int,
        /** Points of the room that were looked for, and those that were found. */
        val tried: Int,
        val good: Int,
        /** The typical error of the size of everything, in parts of it. */
        val doubt: Double,
        /** How much of finishing the map is done. */
        val finished: Double,
        /** How light the image is, from 0 to 255. */
        val light: Double,
        /** Seconds the camera dates its images late: everything here is of that much after. */
        val delay: Double,
        /** The camera, with the axes of the phone, and with those of its image. */
        val phone: Pose,
        val camera: Pose,
        /** How many times the map has changed: 0 if it is not known where in it the phone is. */
        val told: Int,
    )

    private val frame = DoubleArray(20)
    private val now = ThreadLocal.withInitial { DoubleArray(13) }

    /** What the gyroscope says, as Android gives it. */
    fun gyro(timeNs: Long, v: FloatArray) = SlamNative.gyro(engine, timeNs, v[0].toDouble(), v[1].toDouble(), v[2].toDouble())

    /** What the accelerometer says, as Android gives it. */
    fun accel(timeNs: Long, v: FloatArray) = SlamNative.accel(engine, timeNs, v[0].toDouble(), v[1].toDouble(), v[2].toDouble())

    /**
     * Follows the phone in an image, always from the same thread. `timeNs` is the
     * middle of the light of its middle row, that came in for `openNs`: what moves
     * leaves a streak meanwhile. Nothing if the engine failed: there has to be
     * another one.
     */
    fun image(timeNs: Long, openNs: Long, light: ByteBuffer, stride: Int, width: Int, height: Int): Seen? {
        frame.fill(0.0)
        if (!SlamNative.image(engine, timeNs, openNs, light, stride, width, height, frame)) return null
        val f = frame
        val at = place(f, 8)
        return Seen(
            Stage.entries[f[0].toInt()], f[1].toInt(), f[2].toInt(), f[3].toInt(), f[4], f[5], f[6], f[7],
            Pose(at, turn(f, 11, phone(axes))), Pose(at, turn(f, 15, CAMERA)), f[19].toInt(),
        )
    }

    /** Where the camera is at a moment and how the phone moves, if it is known. */
    fun at(timeNs: Long): Motion? {
        val m = now.get()!!
        if (!SlamNative.at(engine, timeNs, m)) return null
        val turning = axes.turning(floatArrayOf(m[10].toFloat(), m[11].toFloat(), m[12].toFloat()))
        return Motion(timeNs * 1.0e-9, Pose(place(m, 0), turn(m, 3, phone(axes))), place(m, 7), turning, Tracking.Full)
    }

    /**
     * Where a camera without errors, with that focal length and the center in the
     * middle, would see each of the pixels: x and y of each one, one after another.
     */
    fun straighten(pixels: FloatArray, width: Int, height: Int, focal: Double) {
        val plain = doubleArrayOf(focal, width / 2.0, height / 2.0)
        val one = DoubleArray(2)
        for (i in 0 until pixels.size - 1 step 2) {
            if (pixels[i].isNaN()) continue
            // For the engine, the center of the first pixel is 0.
            one[0] = pixels[i] - 0.5
            one[1] = pixels[i + 1] - 0.5
            val known = SlamNative.straight(engine, width, one, plain)
            pixels[i] = if (known) one[0].toFloat() else Float.NaN
            pixels[i + 1] = if (known) one[1].toFloat() else Float.NaN
        }
    }

    /** The points of the room that it holds on to. */
    fun cloud(): Cloud? {
        val lens = FloatArray(Cloud.LENS)
        return SlamNative.cloud(engine, lens)?.let { Cloud(it, lens) }
    }

    /** The map is as large as it has to be: from now on it does not change. */
    fun finish() = SlamNative.finish(engine)

    /** Asks for the map, to keep it: [kept] gives it some images later, if there is something new in it. */
    fun keep() = SlamNative.keep(engine)
    fun kept(): ByteArray? = SlamNative.kept(engine)

    /** Keeps in a file everything it is given from now on, to go through it again on a computer (`slam-bench`). */
    fun record(to: File?) = SlamNative.record(engine, to?.path?.toByteArray())
    fun note(text: String) = SlamNative.note(engine, text.toByteArray())

    override fun close() = SlamNative.close(engine)

    companion object {
        val present get() = SlamNative.present

        /** For a room and a camera that are not known. */
        fun open(lens: LensFacts, axes: Axes): Slam? = start(axes) {
            SlamNative.open(
                lens.run { doubleArrayOf(width.toDouble(), height.toDouble(), focalX, focalY, centerX, centerY, degrees.toDouble(), x, y, z, sweep) },
            )
        }

        /** With a map that was kept: for its room or, if it is `fresh`, for another one with the same camera. */
        fun load(map: ByteArray, fresh: Boolean, axes: Axes): Slam? = start(axes) { SlamNative.load(map, fresh) }

        private fun start(axes: Axes, open: () -> Long): Slam? = if (!present) null else open().takeIf { it != 0L }?.let { Slam(it, axes) }

        // The space of the engine is right-handed with Z up; Unity's is
        // left-handed with Y up: the two last axes change places.

        internal fun place(from: DoubleArray, i: Int) = V3(from[i], from[i + 2], from[i + 1])

        /** `side`: from the axes that are wanted to those that were measured, once in Unity's space. */
        internal fun turn(from: DoubleArray, i: Int, side: Quat) = (Quat(-from[i], -from[i + 2], -from[i + 1], from[i + 3]) * side).normalized()

        private val HALF = sqrt(0.5)
        private val TALL = Quat(0.5, 0.5, -0.5, 0.5)
        private val WIDE = Quat(HALF, 0.0, 0.0, HALF)

        /** For the phone in landscape: see [Axes]. */
        internal fun phone(axes: Axes) = if (axes == Axes.Tall) TALL else WIDE

        /** For a camera, that has X along the rows and Y up, against the columns. */
        internal val CAMERA = Quat(-HALF, 0.0, 0.0, HALF)
    }
}
