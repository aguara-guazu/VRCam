package app.vrcam.phone.space

import android.content.Context
import android.hardware.camera2.CameraManager
import app.vrcam.phone.link.Tracking
import java.io.File

/** What the phone knows of itself: for the screen, a few times a second. */
data class TrackerState(
    /** The motion sensors are there and speak. */
    val moving: Boolean = false,
    val tracking: Tracking = Tracking.Lost,
    val trouble: Trouble? = Trouble.Starting,
    /** What was learned of the room and of the sensors, from 0 to 1 each. */
    val around: Float = 0f,
    val moved: Float = 0f,
    val matched: Float = 0f,
    /** How learning the room goes. Nothing with ARCore, that never ends. */
    val learning: RoomTracker.Learning? = null,
    /** From 0 to 1, while it is being finished. */
    val finished: Float = 0f,
    /** Where there is something left to look at: -1 at the left, 1 at the right. */
    val side: Int = 1,
    /** Times that it began again from nothing. */
    val restarts: Int = 0,
)

/** What a phone learns once about its own sensors. */
data class Tuning(
    /** Seconds the camera dates its images late. */
    val delay: Double,
    /** What the gyroscope says when it is still, in radians per second. */
    val still: V3,
)

/**
 * Where the phone is: joins what its camera sees and what its motion sensors
 * feel, and says it two hundred times a second.
 */
class Tracker(private val context: Context, private val axes: Axes, private val listener: Listener) {
    interface Listener {
        /** On the thread of the sensors: it has to be quick. */
        fun onMotion(motion: Motion)

        /** From here on, places are measured from another point. */
        fun onSpace(space: Long)
        fun onLook(look: Look)
        fun onState(state: TrackerState)

        /** What said where the phone is does not work on this one: ARCore, or the engine of the app. */
        fun onFailed(arcore: Boolean)

        /** There is too little light for the camera in use: see [darken]. */
        fun onShort()
    }

    /** With the engine, only for when it does not know where the phone is. */
    private val fusion = Fusion()
    private val timing = Timing()
    private val survey = Survey()
    private val rooms = Rooms(context)
    private val sensors = Sensors(context, object : Sensors.Listener {
        override fun onGyro(timeNs: Long, turning: FloatArray) = turned(timeNs, turning)
        override fun onForce(timeNs: Long, force: FloatArray) = pushed(timeNs, force)
    })
    private val seeing = object : Eyes.Listener {
        override fun onSeen(timeNs: Long, phone: Pose, space: Long, warning: Trouble?) = seen(timeNs, phone, space, warning)
        override fun onTrouble(trouble: Trouble) = lost(trouble)
        override fun onLook(look: Look) = listener.onLook(look)
        override fun onShort() = listener.onShort()
    }

    /** The cameras that can be used to know where the phone is. */
    var lenses = emptyList<Lens>()
        get() = field.ifEmpty { Lens.all(context.getSystemService(CameraManager::class.java)).also { field = it } }
        private set

    /** ARCore instead of the engine of the app. */
    var arcore = false

    /** The camera to use, if it is not to be chosen here. */
    var lens: String? = null

    /** Where to keep everything the engine is given, if it is wanted. */
    var tapes: File? = null
        set(value) {
            field = value
            room?.tapes = value
        }

    /** Whether it is the engine of the app that says where the phone is. */
    val own get() = !arcore && !broken && Slam.present && lenses.isNotEmpty()

    /** Whether it has nothing to learn before it can tell where the phone is. */
    val knows get() = !own || rooms.knows(chosen().room)

    private fun chosen() = lenses.firstOrNull { it.id == lens }
        ?: pick(lenses.first(), Lens.widest(lenses), learning, dim, lenses.filter { rooms.knows(it.room) }.associateWith { rooms.date(it.room) })

    /** Between [learn] and [leave]. */
    private var learning = false

    /** Too little light for the camera that sees the most. */
    private var dim = false

    @Volatile private var broken = false

    /** What it was started with: whether there is a camera, and ARCore. */
    private var allowed: Pair<Boolean, Boolean>? = null

    /** What sees where the phone is gave up. */
    @Volatile private var failed = false
    @Volatile private var eyes: Eyes? = null
    private val room get() = eyes as? RoomTracker

    /** Seconds the camera was known to be late from other days. */
    @Volatile private var tuned: Double? = null
    @Volatile private var trouble: Trouble? = Trouble.Starting
    @Volatile private var last: Motion? = null
    private var space = 0L
    private var force: V3? = null
    private var saidAt = 0L
    private var told = TrackerState()
    private var toldAt = 0L

    /** Whether the images of the camera are wanted. */
    var looks = false
        set(value) {
            field = value
            eyes?.looks = value
        }

    val hasSensors get() = sensors.present

    /** How the phone is and moves now. */
    val motion: Motion? get() = last

    /** What was learned, if it is enough to trust it. */
    val tuning: Tuning? get() = synchronized(timing) { if (timing.sure >= 1.0 && timing.error < 0.25) Tuning(timing.delay, fusion.stillGyro) else null }

    fun tune(tuning: Tuning) {
        tuned = tuning.delay
        fusion.stillGyro = tuning.still
    }

    /** Learns the room again, for the screen that shows how it goes. */
    fun learn() {
        learning = true
        dim = false
        begin()
    }

    private fun begin() {
        synchronized(timing) {
            survey.reset()
            timing.reset()
        }
        allowed?.let { (camera, arcore) -> start(camera, arcore) }
        room?.learn()
    }

    /** There was too little light for the camera in use: another one goes on, if there is one that can. */
    fun darken() {
        val now = room?.lens ?: return
        if (dim) return
        dim = true
        if (chosen() === now) return
        if (learning) begin() else allowed?.let { (camera, arcore) -> start(camera, arcore) }
    }

    /** The room was seen enough: it is made as good as it can be, and kept. */
    fun finish() {
        room?.finish()
    }

    /** That screen is left: if the room was not finished, the one before is still good. */
    fun leave() {
        learning = false
        room?.leave()
    }

    /**
     * With the camera, if it may be used; without it, or in a phone where neither
     * the engine nor ARCore work, only with the motion sensors.
     */
    fun start(camera: Boolean, arcoreReady: Boolean) {
        allowed = camera to arcoreReady
        sensors.start()
        val lens = if (own) chosen() else null
        val now = eyes
        val same = when (now) {
            is RoomTracker -> now.lens === lens
            is ArTracker -> lens == null && arcoreReady
            else -> false
        }
        if (now != null && !same) {
            now.close()
            eyes = null
        }
        if (!camera || lens == null && !arcoreReady) {
            eyes?.pause()
            trouble = Trouble.Failed
            return
        }
        if (eyes == null) {
            failed = false
            eyes = if (lens != null) RoomTracker(context, axes, lens, rooms, seeing).also { it.tapes = tapes } else ArTracker(context, axes, seeing)
        }
        if (trouble == Trouble.Failed && !failed) trouble = Trouble.Starting
        eyes?.looks = looks
        eyes?.start()
    }

    fun pause() {
        allowed = null
        dim = false
        sensors.stop()
        eyes?.pause()
        last = null
        force = null
        fusion.lose()
        if (!failed) trouble = Trouble.Starting
    }

    fun close() {
        sensors.stop()
        eyes?.close()
    }

    internal companion object {
        /**
         * The room is known by one camera, and only that one recognizes it: until it is
         * learned again it goes on being the same. To learn it, the one that sees the
         * most: it always has something to hold on to, and what turns stays in view for
         * longer. But the one that takes the photos sees in places where that one does not.
         * `known` is when each one last kept the room.
         */
        fun <T> pick(photos: T, widest: T, learning: Boolean, dim: Boolean, known: Map<T, Long>): T {
            val best = if (dim) photos else widest
            if (learning || dim && best in known) return best
            return known.maxByOrNull { it.value }?.key ?: best
        }
    }

    private fun pushed(timeNs: Long, v: FloatArray) {
        room?.accel(timeNs, v)
        force = axes.force(v)
    }

    private fun turned(timeNs: Long, v: FloatArray) {
        val room = room
        room?.gyro(timeNs, v)
        val time = timeNs * 1.0e-9
        val gyro = axes.turning(v)
        fusion.imu(time, gyro, force ?: return)
        if (room == null) synchronized(timing) { timing.imu(time, gyro) }
        val motion = room?.at(timeNs) ?: fusion.now() ?: return
        last = motion
        // Some sensors speak more often than they are asked to.
        if (timeNs - saidAt >= 3_500_000L) {
            saidAt = timeNs
            listener.onMotion(motion)
        }
        tell(timeNs)
    }

    private fun seen(timeNs: Long, phone: Pose, space: Long, warning: Trouble?) {
        val time = timeNs * 1.0e-9
        if (space != this.space) {
            this.space = space
            // What was seen of another place does not help in this one.
            synchronized(timing) { survey.reset() }
            listener.onSpace(space)
        }
        trouble = warning
        val delay = synchronized(timing) {
            survey.seen(phone)
            // The engine already counts it.
            if (eyes is RoomTracker) return@synchronized 0.0
            timing.seen(time, phone.turn)
            // What is measured now is better than what was, once it is certain.
            if (timing.sure >= 1.0) timing.delay else tuned ?: 0.0
        }
        fusion.seen(time + delay, phone)
    }

    private fun lost(why: Trouble) {
        trouble = why
        fusion.lose()
        if (why != Trouble.Failed) return
        failed = true
        if (eyes is RoomTracker) broken = true
        listener.onFailed(eyes is ArTracker)
    }

    private fun tell(now: Long) {
        if (now - toldAt < 100_000_000L) return
        toldAt = now
        val motion = last ?: return
        val room = room
        val state = synchronized(timing) {
            TrackerState(
                true, motion.tracking, trouble, survey.around.toFloat(), survey.moved.toFloat(),
                (room?.let { minOf(it.sized, survey.excited) } ?: timing.sure).toFloat(), room?.learning, room?.finished?.toFloat() ?: 0f,
                survey.side, room?.restarts ?: 0,
            )
        }
        if (state != told) {
            told = state
            listener.onState(state)
        }
    }
}
