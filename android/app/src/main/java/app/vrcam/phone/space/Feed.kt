package app.vrcam.phone.space

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.Image
import android.media.ImageReader
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import java.util.concurrent.atomic.DoubleAccumulator
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlin.math.sqrt

/**
 * The images of a camera for the engine: always with the same focus, as sharp
 * as the light lets them be, and dated. The engine works on a thread of its own;
 * the images that come while it is busy are left out, except for the last one.
 */
class Feed(context: Context, private val lens: Lens, private val listener: Listener) {
    /** On the thread of the images. */
    interface Listener {
        /** How light it is, from 0 to 255. The image is only good while this lasts. */
        fun onImage(image: Image, taken: Taken): Double

        /** The camera is of another app, or it does not open. It goes on trying. */
        fun onNoCamera()
    }

    class Taken(
        /** The middle of the light of the middle row, by the clock of the sensors. */
        val timeNs: Long,
        /** Seconds from the first row to the last one. */
        val sweep: Double,
        /** Nanoseconds each row takes light, and how much it is amplified. */
        val exposure: Long,
        val gain: Int,
        /** There is no more light to take. */
        val dark: Boolean,
    )

    /** What the camera says of an image, apart from it. */
    private class Facts(val exposure: Long, val gain: Int, val skew: Long, val settled: Boolean, val sixty: Boolean)

    private val manager = context.getSystemService(CameraManager::class.java)
    private val exposure = lens.exposure?.let { Exposure(it, lens.period) }
    private val spin = DoubleAccumulator(::maxOf, 0.0)
    private var watch: Watch? = null

    /** How fast it turns, so the next images do not smear during a quick turn. */
    fun motion(turning: FloatArray) {
        val (x, y, z) = turning
        spin.accumulate(sqrt((x * x + y * y + z * z).toDouble()))
    }

    /** Needs the permission to use the camera. */
    fun start() {
        if (watch?.ended != false) watch = Watch(watch).also { it.begin() }
    }

    /** Lets go of the camera, without waiting for it. */
    fun stop() {
        watch?.end()
    }

    /** From a start to the next stop. */
    private inner class Watch(private val before: Watch?) {
        private val thread = HandlerThread("camera", Process.THREAD_PRIORITY_DISPLAY)
        private lateinit var handler: Handler
        @Volatile var ended = false
            private set

        // On the thread of the camera.
        private var device: CameraDevice? = null
        private var session: CameraCaptureSession? = null
        private var reader: ImageReader? = null

        // Between both threads.
        private val lock = ReentrantLock()
        private val change = lock.newCondition()
        private var next: Image? = null
        private val facts = object : LinkedHashMap<Long, Facts>() {
            override fun removeEldestEntry(eldest: Map.Entry<Long, Facts>) = size > 24
        }
        private var worker: Thread? = null

        /** Whether the light is decided here, and for how long that has gone wrong. */
        @Volatile private var own = false
        private var odd = 0

        fun begin() {
            thread.start()
            handler = Handler(thread.looper)
            handler.post {
                // The camera, and what the engine does, are of one at a time.
                before?.thread?.join(3000)
                if (ended) return@post
                worker = thread(name = "eyes") { work() }
                open()
            }
        }

        fun end() {
            if (ended) return
            ended = true
            lock.withLock { change.signalAll() }
            handler.post {
                shut()
                worker?.join(2000)
                thread.quitSafely()
            }
        }

        private fun shut() {
            session = null
            device?.close()
            device = null
            lock.withLock {
                next?.close()
                next = null
                facts.clear()
            }
            reader?.close()
            reader = null
        }

        private fun again() {
            shut()
            if (ended) return
            listener.onNoCamera()
            handler.postDelayed({ if (!ended) open() }, 700)
        }

        @SuppressLint("MissingPermission")
        private fun open() {
            own = false
            odd = 0
            val reader = ImageReader.newInstance(lens.size.width, lens.size.height, ImageFormat.YUV_420_888, 4)
            this.reader = reader
            reader.setOnImageAvailableListener({ from ->
                val image = try {
                    from.acquireLatestImage()
                } catch (_: IllegalStateException) {
                    // The engine still has too many.
                    null
                } ?: return@setOnImageAvailableListener
                lock.withLock {
                    next?.close()
                    next = image
                    change.signalAll()
                }
            }, handler)
            try {
                manager.openCamera(lens.device, handler::post, object : CameraDevice.StateCallback() {
                    override fun onOpened(camera: CameraDevice) {
                        if (ended || this@Watch.reader !== reader) return camera.close()
                        device = camera
                        try {
                            configure(camera, reader)
                        } catch (_: CameraAccessException) {
                            again()
                        }
                    }

                    override fun onDisconnected(camera: CameraDevice) = failed(camera)
                    override fun onError(camera: CameraDevice, error: Int) = failed(camera)

                    private fun failed(camera: CameraDevice) {
                        camera.close()
                        if (this@Watch.reader === reader) again()
                    }
                })
            } catch (_: CameraAccessException) {
                again()
            } catch (_: SecurityException) {
                // The user took the permission away.
                again()
            }
        }

        private fun configure(camera: CameraDevice, reader: ImageReader) {
            val ready = object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(session: CameraCaptureSession) {
                    if (device !== camera) return
                    this@Watch.session = session
                    ask()
                }

                override fun onConfigureFailed(session: CameraCaptureSession) {
                    if (device === camera) again()
                }
            }
            val output = OutputConfiguration(reader.surface).apply { lens.physical?.let { setPhysicalCameraId(it) } }
            camera.createCaptureSession(
                SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(output), handler::post, ready),
            )
        }

        /** Tells the camera how the images from now on have to be. */
        private fun ask() {
            val (session, reader) = (session ?: return) to (reader ?: return)
            try {
                val request = session.device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                    addTarget(reader.surface)
                    fun <T> put(key: CaptureRequest.Key<T>, value: T) {
                        if (key in lens.requestKeys) set(key, value)
                        val physical = lens.physical
                        if (physical != null && key in lens.physicalRequestKeys) setPhysicalCameraKey(key, value, physical)
                    }
                    // The pixels must always come from the same geometry. Android
                    // may otherwise rotate/crop a stream for compatibility, and a
                    // logical camera may apply a zoom crop of its own.
                    if (Build.VERSION.SDK_INT >= 31 && CaptureRequest.SCALER_ROTATE_AND_CROP in lens.requestKeys) {
                        put(CaptureRequest.SCALER_ROTATE_AND_CROP, CameraMetadata.SCALER_ROTATE_AND_CROP_NONE)
                    }
                    if (Build.VERSION.SDK_INT >= 30 && CaptureRequest.CONTROL_ZOOM_RATIO in lens.requestKeys) {
                        put(CaptureRequest.CONTROL_ZOOM_RATIO, 1f)
                    }
                    // Whatever moves the image without the phone moving would confuse the engine.
                    put(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, CameraMetadata.CONTROL_VIDEO_STABILIZATION_MODE_OFF)
                    if (lens.steady) put(CaptureRequest.LENS_OPTICAL_STABILIZATION_MODE, CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_OFF)
                    if (lens.focus != null) {
                        put(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_OFF)
                        put(CaptureRequest.LENS_FOCUS_DISTANCE, lens.focus)
                    } else if (CameraMetadata.CONTROL_AF_MODE_AUTO in lens.focusModes) {
                        // It only moves when it is asked to.
                        put(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_AUTO)
                    }
                    if (own && exposure != null) {
                        put(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_OFF)
                        put(CaptureRequest.SENSOR_EXPOSURE_TIME, exposure.time)
                        put(CaptureRequest.SENSOR_SENSITIVITY, exposure.gain)
                        put(CaptureRequest.SENSOR_FRAME_DURATION, lens.period)
                    } else {
                        val rate = lens.rates.filter { lens.fps in it }.maxByOrNull { it.lower }
                        if (rate != null) put(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, rate)
                    }
                }
                session.setRepeatingRequest(request.build(), taken, handler)
            } catch (_: CameraAccessException) {
                // It was taken away: that comes on its own.
            } catch (_: IllegalStateException) {
                // It was closed meanwhile.
            }
        }

        @Suppress("DEPRECATION")
        private fun metadata(result: TotalCaptureResult): CaptureResult {
            val physical = lens.physical ?: return result
            return if (Build.VERSION.SDK_INT >= 31) result.physicalCameraTotalResults[physical] ?: result else result.physicalCameraResults[physical] ?: result
        }

        private val taken = object : CameraCaptureSession.CaptureCallback() {
            override fun onCaptureCompleted(session: CameraCaptureSession, request: CaptureRequest, result: TotalCaptureResult) {
                val capture = metadata(result)
                val time = capture[CaptureResult.SENSOR_TIMESTAMP] ?: return
                val state = capture[CaptureResult.CONTROL_AE_STATE]
                val boost = capture[CaptureResult.CONTROL_POST_RAW_SENSITIVITY_BOOST] ?: 100
                val new = Facts(
                    capture[CaptureResult.SENSOR_EXPOSURE_TIME] ?: 0L,
                    (capture[CaptureResult.SENSOR_SENSITIVITY] ?: 0) * boost / 100,
                    capture[CaptureResult.SENSOR_ROLLING_SHUTTER_SKEW] ?: 0L,
                    state == CameraMetadata.CONTROL_AE_STATE_CONVERGED || state == CameraMetadata.CONTROL_AE_STATE_FLASH_REQUIRED,
                    capture[CaptureResult.STATISTICS_SCENE_FLICKER] == CameraMetadata.STATISTICS_SCENE_FLICKER_60HZ,
                )
                lock.withLock {
                    facts[time] = new
                    change.signalAll()
                }
            }
        }

        private fun work() {
            Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
            var last = Facts(0, 0, 0, settled = false, sixty = false)
            var images = 0
            // Images without anything said of them: some phones date both differently.
            var alone = 0
            while (true) {
                var known: Facts? = null
                val image = lock.withLock {
                    while (!ended && next == null) change.await()
                    if (ended) return
                    val image = next!!
                    next = null
                    // What is said of it may come a little later.
                    var left = if (alone < 10) 40_000_000L else 0L
                    while (!ended && facts[image.timestamp] == null && left > 0) left = change.awaitNanos(left)
                    val its = facts.remove(image.timestamp)
                    alone = if (its == null) alone + 1 else 0
                    known = its ?: facts.values.lastOrNull()
                    image
                }
                val now = known ?: last
                last = now
                val light = image.use {
                    // It is dated when its first row begins to take light. What is
                    // left out of the sensor is so at both sides: the middle is the same.
                    val time = SensorClock.date(it.timestamp) + now.exposure / 2 + now.skew / 2
                    listener.onImage(it, Taken(time, now.skew * lens.rows * 1.0e-9, now.exposure, now.gain, !own || exposure?.short != false))
                }
                images++
                known?.let { decide(it, light, images) }
            }
        }

        /** Less time and more amplification than what the camera would choose. */
        private fun decide(now: Facts, light: Double, images: Int) {
            val exposure = exposure ?: return
            val moved = exposure.moving(spin.thenReset, lens.focalSeen)
            if (!own) {
                // Only once it was tried and went wrong it is left alone.
                if (odd < 0 || now.exposure <= 0 || now.gain <= 0 || !(now.settled || images > lens.fps / 2) || images < 8) return
                exposure.flicker(now.sixty)
                exposure.begin(now.exposure, now.gain)
                own = true
            } else {
                // Black, or as if nobody had asked anything: not every phone does what it says it can.
                odd = if (light < 4 && !exposure.short) odd + 1 else 0
                if (odd > 40) {
                    own = false
                    odd = -1
                } else if (!exposure.seen(light) && !moved) {
                    return
                }
            }
            handler.post(::ask)
        }
    }
}
