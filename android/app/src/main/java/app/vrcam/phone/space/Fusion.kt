package app.vrcam.phone.space

import app.vrcam.phone.link.Tracking
import kotlin.math.abs
import kotlin.math.exp

/** Where the phone is and how it moves, at a moment. */
class Motion(
    val time: Double,
    val pose: Pose,
    /** Meters per second. */
    val velocity: V3,
    /** Radians per second, around the axes of the phone. */
    val turning: V3,
    val tracking: Tracking,
) {
    /** How it will be turned a moment later. */
    fun turnAt(time: Double) = (pose.turn * Quat.of(turning * (time - this.time).coerceIn(0.0, 0.05))).normalized()
}

/**
 * Joins the camera and the motion sensors, for when the engine of the app does
 * not: with ARCore, or while the place is not known. The camera says where the
 * phone is without drifting, some thirty times a second and late; the gyroscope
 * and the accelerometer say how it moves, hundreds of times a second and at
 * once, but only for a moment. What the camera says about a moment that has
 * passed corrects what was believed then, and the movement measured since is
 * added again.
 *
 * Everything is in Unity's axes, those of the phone as in `docs/phone-link.md`:
 * in landscape, X right, Y up, Z out of the lens. Times in seconds, all of them
 * by the clock of the sensors.
 */
class Fusion {
    private class State(
        val time: Double,
        val at: V3,
        val velocity: V3,
        val turn: Quat,
        /** What the sensors said up to this moment, from the one before. */
        val gyro: V3,
        val force: V3,
    )

    private val past = ArrayDeque<State>()
    private var gyroBias = V3.ZERO
    private var forceBias = V3.ZERO
    private var seenAt = Double.NEGATIVE_INFINITY
    private var tracking = Tracking.Lost

    /** What was corrected at once inside and is let out little by little, so that the image does not jump. */
    private var restAt = V3.ZERO
    private var restTurn = Quat.IDENTITY

    /** What the gyroscope reads when it is still: it is worth keeping for the next time. */
    var stillGyro: V3
        get() = gyroBias
        set(value) {
            gyroBias = value
        }

    /** The movement measured between the last two readings. */
    @Synchronized
    fun imu(time: Double, gyro: V3, force: V3) {
        val last = past.lastOrNull()
        if (last == null || time - last.time > 0.25) {
            // The first one, or after a pause: which way is down is all there is to know.
            val turn = when {
                last != null -> last.turn
                force.length > 1.0 -> Quat.between(force, V3.UP)
                else -> return
            }
            past.clear()
            past.addLast(State(time, last?.at ?: V3.ZERO, V3.ZERO, turn, gyro, force))
            if (tracking == Tracking.Lost) tracking = Tracking.Turning
            return
        }
        if (time <= last.time) return
        if (time - seenAt > BLIND) lose()
        rest(gyro, force)
        val fade = exp(-(time - last.time) / LET_OUT)
        restAt *= fade
        restTurn = Quat.of(restTurn.vector() * fade)
        past.addLast(step(last, time, gyro, force))
        while (time - past.first().time > MEMORY) past.removeFirst()
    }

    private fun step(from: State, time: Double, gyro: V3, force: V3): State {
        val dt = time - from.time
        val turned = (gyro + from.gyro) * 0.5 - gyroBias
        var turn = (from.turn * Quat.of(turned * dt)).normalized()
        if (tracking != Tracking.Full) {
            // Without the camera, down is where the weight points in the long run.
            val up = turn.rotate(force)
            if (abs(force.length - GRAVITY) < 1.0) {
                val fix = Quat.between(up, V3.UP).vector() * (dt / LEVEL)
                gyroBias = clip(gyroBias - turn.inverse().rotate(fix) * (1 / (4 * LEVEL)), 0.1)
                turn = (Quat.of(fix) * turn).normalized()
            }
            return State(time, from.at, V3.ZERO, turn, gyro, force)
        }
        val half = from.turn.mix(turn, 0.5)
        val push = half.rotate((force + from.force) * 0.5 - forceBias) - V3.UP * GRAVITY
        val velocity = from.velocity + push * dt
        return State(time, from.at + (from.velocity + velocity) * (dt / 2), velocity, turn, gyro, force)
    }

    private var stillGyroSum = V3.ZERO
    private var stillForceSum = V3.ZERO
    private var stillCount = 0

    /** On a table, whatever the gyroscope says is its error. */
    private fun rest(gyro: V3, force: V3) {
        val count = stillCount.coerceAtLeast(1)
        val moved = (gyro - stillGyroSum * (1.0 / count)).length > 0.015 || (force - stillForceSum * (1.0 / count)).length > 0.15
        if (stillCount > 0 && moved) {
            stillCount = 0
            stillGyroSum = V3.ZERO
            stillForceSum = V3.ZERO
        }
        stillGyroSum += gyro
        stillForceSum += force
        stillCount++
        // Nobody holds a phone this still for a second.
        val mean = stillGyroSum * (1.0 / stillCount)
        if (stillCount >= STILL && mean.length < 0.1) gyroBias = mean
    }

    /** Where the camera says the phone was at a moment that has passed. */
    @Synchronized
    fun seen(time: Double, pose: Pose) {
        val index = past.indexOfLast { it.time <= time }
        // Too old for what is remembered, or from before the start.
        if (index < 0) return
        val before = past[index]
        val shown = shown(past.last())
        val then = step(before, time, before.gyro, before.force)
        val off = pose.at - then.at
        val turned = (then.turn.inverse() * pose.turn).vector()
        val fresh = tracking != Tracking.Full || off.length > JUMP || turned.length > JUMP_TURN
        val corrected = if (fresh) {
            State(time, pose.at, V3.ZERO, pose.turn, before.gyro, before.force)
        } else {
            val gap = (time - seenAt).coerceIn(0.005, 0.1)
            gyroBias = clip(gyroBias - turned * (TURN_BIAS / gap), 0.1)
            forceBias = clip(forceBias - pose.turn.inverse().rotate(off) * (2 * PUSH_BIAS / (gap * gap)), 0.6)
            State(
                time,
                then.at + off * PLACE,
                then.velocity + off * (SPEED / gap),
                (then.turn * Quat.of(turned * TURN)).normalized(),
                before.gyro,
                before.force,
            )
        }
        tracking = Tracking.Full
        seenAt = time
        // What was measured since is added again.
        val since = past.subList(index + 1, past.size).toList()
        while (past.size > index + 1) past.removeLast()
        past.addLast(corrected)
        for (s in since) if (s.time > past.last().time) past.addLast(step(past.last(), s.time, s.gyro, s.force))
        val now = past.last()
        if (fresh) {
            restAt = V3.ZERO
            restTurn = Quat.IDENTITY
        } else {
            restAt = shown.at - now.at
            restTurn = (now.turn.inverse() * shown.turn).normalized()
        }
    }

    /** The camera no longer knows where it is. */
    @Synchronized
    fun lose() {
        if (tracking == Tracking.Full) tracking = Tracking.Turning
    }

    private fun shown(state: State) = Pose(state.at + restAt, (state.turn * restTurn).normalized())

    @Synchronized
    fun now(): Motion? {
        val last = past.lastOrNull() ?: return null
        return Motion(last.time, shown(last), last.velocity, last.gyro - gyroBias, tracking)
    }

    /** How far the last thing the camera said is, in seconds. */
    @Synchronized
    fun late(): Double = (past.lastOrNull()?.time ?: 0.0) - seenAt

    private fun clip(v: V3, most: Double) = if (v.length > most) v * (most / v.length) else v

    private companion object {
        const val GRAVITY = 9.80665
        /** Seconds of movement kept: more than what the camera takes to say something. */
        const val MEMORY = 0.7
        /** Without the camera for this long, the place is no longer known. */
        const val BLIND = 0.35
        const val LET_OUT = 0.05
        /** Seconds it takes to believe the weight about where down is: the hand pushes too. */
        const val LEVEL = 2.5
        const val STILL = 200
        const val JUMP = 0.12
        const val JUMP_TURN = 0.15

        // How much of each correction is taken: those of a filter whose errors
        // fade by a third at each image.
        private const val FADE = 0.68
        const val PLACE = 1 - FADE * FADE * FADE
        const val SPEED = 1.5 * (1 - FADE * FADE) * (1 - FADE)
        const val PUSH_BIAS = 0.5 * (1 - FADE) * (1 - FADE) * (1 - FADE)
        const val TURN = 1 - FADE * FADE
        const val TURN_BIAS = (1 - FADE) * (1 - FADE)
    }
}
