package app.vrcam.phone.space

import android.content.Context
import android.media.Image
import android.os.Build
import android.os.Process
import java.io.File
import java.security.SecureRandom
import kotlin.concurrent.thread
import kotlin.math.ln
import kotlin.math.max

/**
 * The tracking engine of the app, with one camera of the phone. The first time it
 * learns the room; then it only has to recognize it.
 */
class RoomTracker(
    context: Context,
    private val axes: Axes,
    val lens: Lens,
    private val rooms: Rooms,
    private val listener: Eyes.Listener,
) : Eyes, Feed.Listener {
    /** How learning the room goes. */
    enum class Learning {
        /** The phone is somewhere it does not know, and it learns as it goes. */
        Going,

        /** It has seen enough, and it is making it as good as it can be. */
        Finishing,

        /** The room is known: its places do not change any more. */
        Known,
    }

    @Volatile override var looks = false
    @Volatile var learning = Learning.Going
        private set

    /** From 0 to 1, while it finishes. */
    @Volatile var finished = 0.0
        private set

    /**
     * How well it knew the size of things at best, from 0 to 1: enough to keep the
     * room. What is lost of it by looking away for a moment comes back by itself.
     */
    @Volatile var sized = 0.0
        private set

    /** How many times it lost its place for so long that it began again from nothing. */
    @Volatile var restarts = 0
        private set

    /** Where to keep everything it is given, for who develops it. Nothing if it is not wanted. */
    var tapes: File? = null
        set(value) {
            field = value
            slam?.let(::record)
        }

    private val feed = Feed(context, lens, this)
    @Volatile private var slam: Slam? = null
    private var space = 0L
    private var places = 0
    private var failures = 0
    private var dimmed = 0
    private var short = 0

    /** What it knows of the room, and which of the times that it was told it is. */
    private var cloud: Cloud? = null
    private var told = 0

    /** The map was asked for, to keep it. */
    private var asked = false
    private var askedNs = 0L
    @Volatile private var closed = false

    /** What the next engine has to be for: the room that is known, or a new one. */
    @Volatile private var fresh = false
    @Volatile private var renew = false

    override fun start() {
        if (!closed) feed.start()
    }

    override fun pause() = feed.stop()

    override fun close() {
        closed = true
        feed.stop()
        slam?.close()
        slam = null
    }

    /** What the sensors say, as Android gives it. */
    fun gyro(timeNs: Long, turning: FloatArray) {
        feed.motion(turning)
        slam?.gyro(timeNs, turning)
    }

    fun accel(timeNs: Long, force: FloatArray) {
        slam?.accel(timeNs, force)
    }

    /** Where the phone is, up to the last thing the sensors said. */
    fun at(timeNs: Long): Motion? = slam?.at(timeNs)

    /** Whether it has a room to recognize. */
    val knows get() = rooms.knows(lens.room)

    /** Learns a room from the beginning. The one it knew is kept until this one is finished. */
    fun learn() {
        learning = Learning.Going
        fresh = true
        renew = true
    }

    /** Goes back to the room that was kept, if the new one was not finished. */
    fun leave() {
        if (learning != Learning.Going || !fresh) return
        fresh = false
        renew = knows
    }

    /** The room was seen enough. */
    fun finish() {
        if (learning != Learning.Going) return
        learning = Learning.Finishing
        slam?.finish()
    }

    private fun begin(taken: Feed.Taken): Slam? {
        slam?.close()
        val kept = rooms.load(lens.room)
        // What it does apart is less urgent than following the phone.
        Process.setThreadPriority(Process.THREAD_PRIORITY_DEFAULT)
        val known = if (kept != null && !fresh) Slam.load(kept.map, false, axes) else null
        // Where it is in the phone does not change from one room to another.
        val new = known ?: kept?.let { Slam.load(it.map, true, axes) } ?: Slam.open(lens.facts(taken.sweep.takeIf { it > 0 } ?: SWEEP), axes)
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
        space = if (known != null) kept!!.space else 0
        learning = if (known != null) Learning.Known else Learning.Going
        places = 0
        dimmed = 0
        short = 0
        cloud = null
        told = 0
        restarts = 0
        asked = false
        askedNs = 0
        finished = 0.0
        sized = if (known != null) 1.0 else 0.0
        slam = new
        if (tapes != null) new?.let(::record)
        if (closed) new?.close()
        return new
    }

    private fun record(slam: Slam) {
        val folder = tapes
        folder?.mkdirs()
        slam.record(folder?.let { File(it, "${System.currentTimeMillis()}.tape") })
        slam.note("${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE}, $lens")
    }

    override fun onNoCamera() = listener.onTrouble(Trouble.Camera)

    override fun onImage(image: Image, taken: Feed.Taken): Double {
        if (closed) return LIGHT
        val slam = if (renew || slam == null) {
            renew = false
            begin(taken)
        } else {
            slam
        }
        val (width, height) = image.width to image.height
        val plane = image.planes[0]
        val seen = slam?.image(taken.timeNs, if (lens.streaks) taken.exposure else 0, plane.buffer, plane.rowStride, width, height)
        if (seen == null) {
            slam?.close()
            this.slam = null
            // Where it was when it failed may be what makes it fail.
            fresh = fresh || ++failures > 1
            listener.onTrouble(if (failures >= MOST_FAILURES) Trouble.Failed else Trouble.Starting)
            return LIGHT
        }
        if (tapes != null) taken.run { slam.note("exposure ${exposure / 1000} us, gain $gain, sweep ${(sweep * 1.0e6).toInt()} us, late ${(SensorClock.now() - timeNs) / 1000} us") }
        val time = taken.timeNs + (seen.delay * 1.0e9).toLong()
        val here = seen.stage == Slam.Stage.Moving
        if (here && learning != Learning.Known && (space == 0L || seen.places != places)) {
            if (places != 0 && learning == Learning.Going) {
                restarts++
                sized = 0.0
            }
            places = seen.places
            space = number()
        }
        if (learning == Learning.Going && here) sized = max(sized, (ln(ROUGH / seen.doubt) / ln(ROUGH / FINE)).coerceIn(0.0, 1.0))
        if (learning == Learning.Finishing) finish(slam, seen)
        if (learning == Learning.Known && here) keep(slam, taken.timeNs)
        if (here) failures = 0

        dimmed = if (seen.light < DARK && taken.dark) dimmed + 1 else 0
        val weak = here && seen.good < FEW
        // Another camera may take more light. Once this one learned something it is late to change.
        short = if (seen.light < SHORT && taken.dark) short + 1 else 0
        if (short == lens.fps && (weak || !here || learning == Learning.Going && sized < LITTLE)) listener.onShort()
        val trouble = when {
            dimmed > 10 && (weak || !here) -> Trouble.Dark
            weak -> if (moves(slam, taken.timeNs) > QUICK) Trouble.Fast else Trouble.Plain
            here -> null
            seen.stage == Slam.Stage.Waiting -> Trouble.Still
            seen.stage == Slam.Stage.Lost -> Trouble.Searching
            else -> Trouble.Aside
        }
        if (here) listener.onSeen(time, seen.phone, space, trouble) else if (trouble != null) listener.onTrouble(trouble)
        if (looks) {
            val from = if (!here) null else {
                val straighten = { pixels: FloatArray -> slam.straighten(pixels, width, height, lens.focal) }
                Look.From(time, seen.camera, lens.focal.toFloat(), lens.focal.toFloat(), width / 2f, height / 2f, straighten)
            }
            val upright = if (axes == Axes.Tall) 90 else 0
            listener.onLook(Look.of(image, ((lens.degrees - upright) / 90).mod(4), from, marks(slam, seen)))
        }
        return seen.light
    }

    /** What it knows of the room, to be drawn over the image it was seen in. */
    private fun marks(slam: Slam, seen: Slam.Seen): Marks? {
        if (seen.told == 0) return null
        if (seen.told != told) {
            told = seen.told
            cloud = slam.cloud()
        }
        return cloud?.let { Marks(it, seen.camera, learning) }
    }

    private fun finish(slam: Slam, seen: Slam.Seen) {
        finished = seen.finished
        if (seen.finished < 1) return
        if (!asked) {
            asked = true
            slam.keep()
            return
        }
        val map = slam.kept() ?: return
        asked = false
        // As finished, everything may have moved a little: it is another space.
        space = number()
        rooms.save(lens.room, Rooms.Room(space, map))
        fresh = false
        learning = Learning.Known
    }

    /**
     * Keeps the room again as it is used: with what was not seen the first time,
     * without what is not there any more, and with the camera better known.
     */
    private fun keep(slam: Slam, timeNs: Long) {
        if (asked) {
            slam.kept()?.let {
                asked = false
                val room = Rooms.Room(space, it)
                thread(name = "room") { rooms.save(lens.room, room) }
            }
        }
        if (timeNs - askedNs < AGAIN) return
        // The first minute counts from when it begins to be used.
        if (askedNs != 0L) {
            asked = true
            slam.keep()
        }
        askedNs = timeNs
    }

    private fun moves(slam: Slam, timeNs: Long) = slam.at(timeNs)?.turning?.length ?: 0.0

    private companion object {
        /** Any number, but not one that was used before. */
        fun number() = 1 + (SecureRandom().nextLong() and 0xF_FFFF_FFFF_FFFFL)

        const val MOST_FAILURES = 4

        /** How often a room that is known is kept again, in nanoseconds. */
        const val AGAIN = 60_000_000_000L

        /** Of a camera that does not say it, in seconds. */
        const val SWEEP = 0.025

        /** The doubt about the size with which the place begins to be known, and with which it is good. */
        const val ROUGH = 0.02
        const val FINE = 0.0045

        /** Points of the room that are too few to be sure. */
        const val FEW = 25
        const val DARK = 32.0

        /** An image that a camera that takes four times as much light would see well. */
        const val SHORT = 55.0

        /** Of `sized`: what is lost by beginning again is not much. */
        const val LITTLE = 0.3
        const val LIGHT = 105.0

        /** Radians per second. */
        const val QUICK = 2.0
    }
}
