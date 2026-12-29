package app.vrcam.phone.space

import kotlin.math.sqrt

/**
 * The motion sensors use the axes of the device as it is held "naturally", with
 * Z out of the screen. Here everything is measured along the phone in
 * landscape, with its top edge at the left: X right, Y up, Z out of the lens,
 * left-handed as in Unity.
 */
enum class Axes(
    /** From the axes of the sensors, already in Unity's space, to those of the phone. */
    val toPhone: Quat,
) {
    /** A phone, which stands. */
    Tall(Quat(0.0, 0.0, -sqrt(0.5), sqrt(0.5))),

    /** A tablet that is described lying down. */
    Wide(Quat.IDENTITY);

    /** What the gyroscope says. */
    fun turning(v: FloatArray) = when (this) {
        Tall -> V3(v[1].toDouble(), -v[0].toDouble(), v[2].toDouble())
        Wide -> V3(-v[0].toDouble(), -v[1].toDouble(), v[2].toDouble())
    }

    /** What the accelerometer says. */
    fun force(v: FloatArray) = when (this) {
        Tall -> V3(-v[1].toDouble(), v[0].toDouble(), -v[2].toDouble())
        Wide -> V3(v[0].toDouble(), v[1].toDouble(), -v[2].toDouble())
    }
}
