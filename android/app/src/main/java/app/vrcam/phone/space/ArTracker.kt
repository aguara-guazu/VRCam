package app.vrcam.phone.space

import android.content.Context
import android.opengl.GLES20
import android.os.Process
import app.vrcam.phone.video.Egl
import com.google.ar.core.Anchor
import com.google.ar.core.Camera
import com.google.ar.core.CameraConfig
import com.google.ar.core.CameraConfigFilter
import com.google.ar.core.Config
import com.google.ar.core.Frame
import com.google.ar.core.Session
import com.google.ar.core.TrackingFailureReason
import com.google.ar.core.TrackingState
import com.google.ar.core.exceptions.CameraNotAvailableException
import com.google.ar.core.exceptions.FatalException
import com.google.ar.core.exceptions.NotYetAvailableException
import com.google.ar.core.exceptions.ResourceExhaustedException
import com.google.ar.core.exceptions.DeadlineExceededException
import com.google.ar.core.exceptions.UnavailableException
import java.security.SecureRandom
import java.util.EnumSet
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.roundToInt

/**
 * ARCore, on a thread of its own: with the cameras of the phone, and its depth
 * sensor if it has one, it says where the phone is. It is for the phones where
 * the engine of the app does not work, and to compare.
 */
class ArTracker(private val context: Context, private val axes: Axes, private val listener: Eyes.Listener) : Eyes {
    @Volatile override var looks = false

    private val lock = ReentrantLock()
    private val change = lock.newCondition()
    private var awake = false
    private var closed = false
    private var worker: Thread? = null

    private var session: Session? = null
    private var anchor: Anchor? = null
    private var space = 0L
    private var lastTime = 0L

    /** Since when ARCore does not recognize the room, although it follows the phone. */
    private var strangeSince = 0L

    override fun start() = lock.withLock {
        awake = true
        change.signalAll()
        if (worker == null) worker = thread(name = "arcore") { run() }
    }

    override fun pause() = lock.withLock {
        awake = false
        change.signalAll()
    }

    override fun close() {
        lock.withLock {
            closed = true
            change.signalAll()
        }
        worker?.join(2000)
    }

    private fun run() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
        var running = false
        var failures = 0
        val gl = try {
            Egl(null)
        } catch (_: IllegalStateException) {
            listener.onTrouble(Trouble.Failed)
            return
        }
        try {
            val texture = IntArray(1)
            GLES20.glGenTextures(1, texture, 0)
            while (true) {
                val (on, end) = lock.withLock { awake to closed }
                if (end) break
                if (!on) {
                    if (running) session?.pause()
                    running = false
                    lock.withLock { while (!awake && !closed) change.await() }
                    continue
                }
                try {
                    val current = session ?: open(texture[0]).also { session = it }
                    if (!running) {
                        current.resume()
                        running = true
                    }
                    step(current.update())
                    failures = 0
                } catch (_: CameraNotAvailableException) {
                    listener.onTrouble(Trouble.Camera)
                    if (running) session?.pause()
                    running = false
                    Thread.sleep(700)
                } catch (_: FatalException) {
                    // It cannot go on: from the start, and the room is learned again.
                    session?.close()
                    session = null
                    running = false
                    anchor = null
                    if (++failures == MOST_FAILURES) {
                        listener.onTrouble(Trouble.Failed)
                        return
                    }
                    listener.onTrouble(Trouble.Starting)
                    Thread.sleep(500L * failures)
                }
            }
        } catch (_: UnavailableException) {
            listener.onTrouble(Trouble.Failed)
        } catch (_: SecurityException) {
            // The user took the permission away.
            listener.onTrouble(Trouble.Camera)
        } finally {
            session?.close()
            gl.close()
        }
    }

    private fun open(texture: Int): Session {
        val session = Session(context)
        val filter = CameraConfigFilter(session).setFacingDirection(CameraConfig.FacingDirection.BACK)
        // Sixty camera updates cut visual correction latency in half. ARCore only
        // exposes this list on devices that can sustain it, otherwise use thirty.
        val fast = session.getSupportedCameraConfigs(filter.setTargetFps(EnumSet.of(CameraConfig.TargetFps.TARGET_FPS_60)))
        val configs = fast.ifEmpty {
            session.getSupportedCameraConfigs(filter.setTargetFps(EnumSet.of(CameraConfig.TargetFps.TARGET_FPS_30)))
        }
        // The more cameras and sensors it uses to place itself, the better;
        // and an image large enough to see the code on the monitor well.
        configs.maxByOrNull { config ->
            var points = 0
            if (config.stereoCameraUsage == CameraConfig.StereoCameraUsage.REQUIRE_AND_USE) points += 4
            if (config.depthSensorUsage == CameraConfig.DepthSensorUsage.REQUIRE_AND_USE) points += 2
            if (config.imageSize.width == 1280) points += 1
            points
        }?.let { session.cameraConfig = it }
        session.configure(
            Config(session)
                .setUpdateMode(Config.UpdateMode.BLOCKING)
                .setFocusMode(Config.FocusMode.FIXED)
                .setPlaneFindingMode(Config.PlaneFindingMode.DISABLED)
                .setLightEstimationMode(Config.LightEstimationMode.DISABLED)
                .setDepthMode(Config.DepthMode.DISABLED),
        )
        session.setCameraTextureName(texture)
        return session
    }

    private fun step(frame: Frame) {
        val time = frame.timestamp
        if (time == 0L || time == lastTime) return
        lastTime = time
        val camera = frame.camera
        val seen = pose(camera.pose)
        val phone = Pose(seen.at, (pose(frame.androidSensorPose).turn * axes.toPhone).normalized())
        val origin = if (camera.trackingState == TrackingState.TRACKING) origin(phone) else null
        val from = origin?.inverse()
        val date = SensorClock.date(time)
        if (from != null) {
            listener.onSeen(date, from * phone, space)
        } else {
            listener.onTrouble(
                when (camera.trackingFailureReason) {
                    TrackingFailureReason.INSUFFICIENT_LIGHT -> Trouble.Dark
                    TrackingFailureReason.EXCESSIVE_MOTION -> Trouble.Fast
                    TrackingFailureReason.INSUFFICIENT_FEATURES -> Trouble.Plain
                    TrackingFailureReason.CAMERA_UNAVAILABLE -> Trouble.Camera
                    else -> Trouble.Starting
                },
            )
        }
        if (looks) look(frame, camera, from, phone, seen, date)
    }

    /**
     * Where the space of the phone is, in the one of ARCore. ARCore moves its
     * own as it understands the room better; what it says of a point it was
     * told to keep moves along.
     */
    private fun origin(phone: Pose): Pose? {
        anchor?.let { kept ->
            when (kept.trackingState) {
                TrackingState.TRACKING -> {
                    // Both are upright: any other turn would only be an error.
                    val at = pose(kept.pose)
                    strangeSince = 0
                    val yaw = 2 * atan2(at.turn.y, at.turn.w)
                    return Pose(at.at, Quat.of(V3.UP * yaw))
                }
                TrackingState.PAUSED -> {
                    if (strangeSince == 0L) strangeSince = lastTime
                    if (lastTime - strangeSince < STRANGE_FOR) return null
                    // It is another room, or it changed too much.
                    kept.detach()
                    anchor = null
                }
                TrackingState.STOPPED -> anchor = null
            }
        }
        val at = phone.at
        val here = com.google.ar.core.Pose.makeTranslation(at.x.toFloat(), at.y.toFloat(), -at.z.toFloat())
        anchor = try {
            session?.createAnchor(here)
        } catch (_: ResourceExhaustedException) {
            null
        }
        strangeSince = 0
        // Any number, but not one that was used before.
        space = 1 + (SecureRandom().nextLong() and 0xF_FFFF_FFFF_FFFFL)
        return if (anchor == null) null else Pose(at, Quat.IDENTITY)
    }

    private fun look(frame: Frame, camera: Camera, from: Pose?, phone: Pose, seen: Pose, date: Long) {
        val image = try {
            frame.acquireCameraImage()
        } catch (_: NotYetAvailableException) {
            return
        } catch (_: ResourceExhaustedException) {
            return
        } catch (_: DeadlineExceededException) {
            return
        }
        image.use {
            // How the image is turned on the phone: a whole number of quarters.
            val up = (phone.turn.inverse() * seen.turn).rotate(V3.UP)
            val quarters = (atan2(up.x, up.y) / (PI / 2)).roundToInt().mod(4)
            val lens = camera.imageIntrinsics
            val place = from?.let { Look.From(date, it * seen, lens.focalLength[0], lens.focalLength[1], lens.principalPoint[0], lens.principalPoint[1]) }
            listener.onLook(Look.of(it, (4 - quarters) % 4, place))
        }
    }

    private fun pose(p: com.google.ar.core.Pose) = Pose.fromGl(p.translation, p.rotationQuaternion)

    private companion object {
        /** Nanoseconds. */
        const val STRANGE_FOR = 6_000_000_000L
        const val MOST_FAILURES = 5
    }
}
