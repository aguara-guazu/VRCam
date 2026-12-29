package app.vrcam.phone.space

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import kotlin.math.abs

/**
 * The camera alone, to read the code that connects the phone.
 */
class Viewfinder(context: Context, private val onLook: (Look) -> Unit, private val onGivenUp: () -> Unit) {
    private val manager = context.getSystemService(CameraManager::class.java)
    private var thread: HandlerThread? = null
    private var reader: ImageReader? = null
    private var camera: CameraDevice? = null
    private var tries = 0

    /** Needs the permission to use the camera. */
    fun start() {
        if (thread != null) return
        val thread = HandlerThread("viewfinder").also { it.start() }
        this.thread = thread
        tries = 0
        open(Handler(thread.looper))
    }

    /** Another part of the app may still be letting go of the camera: it is tried for a while. */
    private fun onFailed() {
        val thread = thread ?: return
        if (++tries > MOST_TRIES) return onGivenUp()
        val handler = Handler(thread.looper)
        handler.postDelayed({ if (this.thread === thread) open(handler) }, 500)
    }

    @SuppressLint("MissingPermission")
    private fun open(handler: Handler) {
        reader?.close()
        reader = null
        try {
            val ids = manager.cameraIdList.toList()
            fun facts(id: String) = manager.getCameraCharacteristics(id)
            val id = ids.firstOrNull { facts(it)[CameraCharacteristics.LENS_FACING] == CameraCharacteristics.LENS_FACING_BACK } ?: ids.firstOrNull() ?: return onFailed()
            val sizes = facts(id)[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]?.getOutputSizes(ImageFormat.YUV_420_888).orEmpty()
            val size = sizes.minByOrNull { abs(it.width - 1280) + abs(it.height - 720) } ?: return onFailed()
            val sensor = facts(id)[CameraCharacteristics.SENSOR_ORIENTATION] ?: 90
            // The phone is held in landscape, a quarter of a turn from standing.
            val quarters = ((sensor - 90) / 90).mod(4)
            val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 3)
            this.reader = reader
            reader.setOnImageAvailableListener({ from -> from.acquireLatestImage()?.use { onLook(Look.of(it, quarters, null)) } }, handler)
            manager.openCamera(id, handler::post, Opened(reader, handler))
        } catch (_: CameraAccessException) {
            onFailed()
        } catch (_: SecurityException) {
            onFailed()
        }
    }

    private inner class Opened(private val reader: ImageReader, private val handler: Handler) : CameraDevice.StateCallback() {
        override fun onOpened(device: CameraDevice) {
            if (thread == null) return device.close()
            camera = device
            try {
                val request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                    addTarget(reader.surface)
                    set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
                }
                val ready = object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(session: CameraCaptureSession) = try {
                        session.setRepeatingRequest(request.build(), null, handler)
                        Unit
                    } catch (_: CameraAccessException) {
                        onFailed()
                    } catch (_: IllegalStateException) {
                        // It was closed meanwhile.
                    }

                    override fun onConfigureFailed(session: CameraCaptureSession) = onFailed()
                }
                device.createCaptureSession(
                    SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(OutputConfiguration(reader.surface)), handler::post, ready),
                )
            } catch (_: CameraAccessException) {
                onFailed()
            }
        }

        override fun onDisconnected(device: CameraDevice) {
            device.close()
            onFailed()
        }

        override fun onError(device: CameraDevice, error: Int) {
            device.close()
            onFailed()
        }
    }

    fun stop() {
        val thread = thread ?: return
        this.thread = null
        // On its own thread, so that nothing arrives halfway.
        Handler(thread.looper).post {
            camera?.close()
            camera = null
            reader?.close()
            reader = null
            thread.quitSafely()
        }
    }

    private companion object {
        const val MOST_TRIES = 8
    }
}
