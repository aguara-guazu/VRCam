package app.vrcam.phone.space

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/*
 * Vectors, rotations and poses, in Unity's axes: left-handed, Y up, meters.
 * The companion does the same in `companion/src/phone/math.rs`.
 */

data class V3(val x: Double, val y: Double, val z: Double) {
    operator fun plus(o: V3) = V3(x + o.x, y + o.y, z + o.z)
    operator fun minus(o: V3) = V3(x - o.x, y - o.y, z - o.z)
    operator fun times(k: Double) = V3(x * k, y * k, z * k)
    fun dot(o: V3) = x * o.x + y * o.y + z * o.z
    fun cross(o: V3) = V3(y * o.z - z * o.y, z * o.x - x * o.z, x * o.y - y * o.x)
    val length get() = sqrt(dot(this))

    companion object {
        val ZERO = V3(0.0, 0.0, 0.0)
        val UP = V3(0.0, 1.0, 0.0)
        val FORWARD = V3(0.0, 0.0, 1.0)
    }
}

data class Quat(val x: Double, val y: Double, val z: Double, val w: Double) {
    /** First the other, then this one, as with matrices. */
    operator fun times(o: Quat) = Quat(
        w * o.x + x * o.w + y * o.z - z * o.y,
        w * o.y + y * o.w + z * o.x - x * o.z,
        w * o.z + z * o.w + x * o.y - y * o.x,
        w * o.w - x * o.x - y * o.y - z * o.z,
    )

    fun normalized(): Quat {
        val n = sqrt(x * x + y * y + z * z + w * w)
        return if (n < 1.0e-9 || !n.isFinite()) IDENTITY else Quat(x / n, y / n, z / n, w / n)
    }

    fun inverse() = Quat(-x, -y, -z, w)

    fun rotate(v: V3): V3 {
        val u = V3(x, y, z)
        val t = u.cross(v) * 2.0
        return v + t * w + u.cross(t)
    }

    /** The shortest turn, as an axis with the length of the angle in radians. */
    fun vector(): V3 {
        val sign = if (w < 0) -1.0 else 1.0
        val v = V3(x, y, z) * sign
        val s = v.length
        return if (s < 1.0e-9) v * 2.0 else v * (2.0 * atan2(s, abs(w)) / s)
    }

    fun angleTo(o: Quat) = (inverse() * o).vector().length

    /** From one to the other along the shortest way. */
    fun mix(o: Quat, t: Double) = (this * of((inverse() * o).vector() * t)).normalized()

    companion object {
        val IDENTITY = Quat(0.0, 0.0, 0.0, 1.0)

        /** A turn of `v.length` radians around `v`. */
        fun of(v: V3): Quat {
            val angle = v.length
            if (angle < 1.0e-9) return Quat(v.x / 2, v.y / 2, v.z / 2, 1.0).normalized()
            val s = sin(angle / 2) / angle
            return Quat(v.x * s, v.y * s, v.z * s, cos(angle / 2))
        }

        /** The shortest turn that takes one direction to another. */
        fun between(from: V3, to: V3): Quat {
            val a = from * (1.0 / from.length)
            val b = to * (1.0 / to.length)
            val axis = a.cross(b)
            val w = 1.0 + a.dot(b)
            if (w > 1.0e-6) return Quat(axis.x, axis.y, axis.z, w).normalized()
            // Opposite: half a turn around anything square to them.
            val side = if (abs(a.x) < 0.9) V3(1.0, 0.0, 0.0) else V3(0.0, 0.0, 1.0)
            val square = a.cross(side)
            return Quat(square.x, square.y, square.z, 0.0).normalized()
        }
    }
}

data class Pose(val at: V3, val turn: Quat) {
    operator fun times(o: Pose) = Pose(apply(o.at), (turn * o.turn).normalized())
    fun apply(p: V3) = turn.rotate(p) + at
    fun inverse(): Pose {
        val back = turn.inverse()
        return Pose(back.rotate(at) * -1.0, back)
    }

    companion object {
        val IDENTITY = Pose(V3.ZERO, Quat.IDENTITY)

        /**
         * From a pose of a right-handed space whose third axis points backwards
         * (OpenGL, ARCore) to Unity's: Z changes sign.
         */
        fun fromGl(t: FloatArray, q: FloatArray) = Pose(
            V3(t[0].toDouble(), t[1].toDouble(), -t[2].toDouble()),
            Quat(-q[0].toDouble(), -q[1].toDouble(), q[2].toDouble(), q[3].toDouble()).normalized(),
        )
    }
}
