package app.vrcam.phone.space

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.view.Surface
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * How the phone is held and how its screen is. Everything goes in quarters of a
 * turn to the right, from the phone in landscape with its top edge at the left
 * ([Axes]): the image of the game is fixed to the body of the phone like that.
 */
object Grip {
    /** Quarters that what is straight along the phone in landscape needs to be straight on the screen. */
    fun screen(rotation: Int, axes: Axes) = ((if (axes == Axes.Tall) Surface.ROTATION_90 else Surface.ROTATION_0) - rotation).mod(4)

    /** Quarters it needs to be read upright, from where up is along the phone. A small tilt changes nothing. */
    fun held(up: V3, before: Int): Int {
        // Lying on its back it has no side up: the last one stays.
        if (hypot(up.x, up.y) < 0.5 * up.length) return before
        val quarters = atan2(up.x, up.y) / (PI / 2)
        val off = abs((quarters - before).mod(4.0).let { if (it > 2) it - 4 else it })
        return if (off > 0.62) quarters.roundToInt().mod(4) else before
    }

    /** From a point of the image on the screen to the same one along the phone in landscape. Both from 0 to 1, from the top left. */
    fun toImage(x: Float, y: Float, screen: Int) = when (screen.mod(4)) {
        0 -> x to y
        1 -> y to 1 - x
        2 -> 1 - x to 1 - y
        else -> 1 - y to x
    }

    /** The other way round. */
    fun toScreen(x: Float, y: Float, screen: Int) = toImage(x, y, -screen)
}

/** Which side of the phone is up, while nothing else is measuring how it is. */
class Plumb(context: Context, private val axes: Axes, private val onUp: (V3) -> Unit) : SensorEventListener {
    private val manager = context.getSystemService(SensorManager::class.java)
    private val accelerometer = manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private var up: V3? = null

    var on = false
        set(value) {
            if (field == value) return
            field = value
            up = null
            if (value) manager.registerListener(this, accelerometer, SensorManager.SENSOR_DELAY_UI) else manager.unregisterListener(this)
        }

    override fun onSensorChanged(event: SensorEvent) {
        val now = axes.force(event.values)
        // The hand pushes it too: only what lasts counts.
        val smooth = up?.let { it + (now - it) * 0.2 } ?: now
        up = smooth
        onUp(smooth)
    }

    override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
}
