package app.vrcam.phone.space

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.SystemClock
import kotlin.math.abs

/** The clock everything about the movement is dated with. */
object SensorClock {
    fun now(): Long = SystemClock.elapsedRealtimeNanos()

    /**
     * Some phones date their sensors or their camera with the clock that stops
     * while they sleep: that date, by this clock.
     */
    fun date(time: Long): Long {
        val apart = SystemClock.elapsedRealtimeNanos() - System.nanoTime()
        val now = SystemClock.elapsedRealtimeNanos()
        return if (abs(now - time) <= abs(now - apart - time)) time else time + apart
    }
}

/** The gyroscope and the accelerometer, on a thread of their own. Each one says its own when it has it. */
class Sensors(context: Context, private val listener: Listener) : SensorEventListener {
    interface Listener {
        /** Along the axes of the phone as Android has them. */
        fun onGyro(timeNs: Long, turning: FloatArray)
        fun onForce(timeNs: Long, force: FloatArray)
    }

    private val manager = context.getSystemService(SensorManager::class.java)

    // Android corrects the others as it goes, in leaps: here what they add alone
    // is followed all the time.
    private val gyroscope = manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE_UNCALIBRATED) ?: manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private val accelerometer = manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER_UNCALIBRATED) ?: manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private var thread: HandlerThread? = null

    val present get() = gyroscope != null && accelerometer != null

    fun start() {
        if (!present || thread != null) return
        val thread = HandlerThread("sensors", Process.THREAD_PRIORITY_URGENT_DISPLAY).also { it.start() }
        val handler = Handler(thread.looper)
        // 200 a second: more would need a permission, and measured with recordings
        // it adds nothing.
        manager.registerListener(this, accelerometer, PERIOD_US, 0, handler)
        manager.registerListener(this, gyroscope, PERIOD_US, 0, handler)
        this.thread = thread
    }

    fun stop() {
        manager.unregisterListener(this)
        thread?.quitSafely()
        thread = null
    }

    override fun onSensorChanged(event: SensorEvent) {
        val time = SensorClock.date(event.timestamp)
        if (event.sensor === gyroscope) listener.onGyro(time, event.values) else listener.onForce(time, event.values)
    }

    override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit

    private companion object {
        const val PERIOD_US = 5000
    }
}
