package app.vrcam.phone

import org.json.JSONObject

/*
 * What the companion tells of the game and of the camera (see "Link" in
 * `docs/phone-link.md`), ready for the screens.
 */

private fun JSONObject.real(name: String) = optDouble(name, 0.0).toFloat()
private fun JSONObject.text(name: String) = if (isNull(name)) null else optString(name)

data class Status(
    /** `unknown`, `closed`, `minimized`, `hidden` or `ok`. */
    val game: String,
    /** The camera of the avatar is on. Nothing if it was never seen. */
    val camera: Boolean?,
    /** `off`, `starting` or `on`. */
    val mode: String,
    /** The camera of the avatar was asked and did not answer: there is none, or it is an old one. */
    val silent: Boolean,
    val headset: Boolean,
    /** Where the phone is in the world: `none`, `free`, `near` or `exact`. */
    val place: String,
    /** It is where it was the last time: nobody checked that it still is. */
    val again: Boolean,
    /** The place of the code on the monitor is known. */
    val code: Boolean,
    /** Why there is no image. */
    val problem: String?,
) {
    val on get() = mode == "on"
    val exact get() = place == "exact"
    /**
     * What to place the phone with. The code is for a room that was learned again. If the
     * place is the one of another day and it is off, the headset measures from somewhere
     * else: the place of the code went with it, and only a controller helps.
     */
    val best get() = if (code && !exact) "code" else "device"

    companion object {
        fun of(e: JSONObject) = Status(
            game = e.optString("game", "unknown"),
            camera = if (e.isNull("camera")) null else e.optBoolean("camera"),
            mode = e.optString("mode", "off"),
            silent = e.optBoolean("silent"),
            headset = e.optBoolean("headset"),
            place = e.optString("place", "none"),
            again = e.optBoolean("again"),
            code = e.optBoolean("code"),
            problem = e.text("problem"),
        )
    }
}

/** What the camera is doing, ten times a second. */
data class Live(
    val shutter: Int,
    val aperture: Int,
    val iso: Int,
    val focal: Float,
    /** Meters. */
    val focus: Float,
    /** Stops away from the right exposure. */
    val meter: Float,
    val bias: Float,
    /** P, A, S or M. */
    val mode: Int,
    /** One shot, continuous or by hand. */
    val af: Int,
    val autoIso: Boolean,
    val locked: Boolean,
    val selfie: Boolean,
    val exposing: Boolean,
    val holding: Boolean,
    /** The game shows the photo that was just taken. */
    val review: Boolean,
    val following: Boolean,
    val inSight: Boolean,
    /** Where it focuses, as a part of the image, from its top left corner. */
    val x: Float,
    val y: Float,
    /** Milliseconds from moving the phone to seeing it in the game. */
    val latency: Int?,
    val fps: Int,
) {
    companion object {
        fun of(e: JSONObject) = Live(
            shutter = e.optInt("shutter"), aperture = e.optInt("aperture"), iso = e.optInt("iso"),
            focal = e.real("focal"), focus = e.real("focus"), meter = e.real("meter"), bias = e.real("bias"),
            mode = e.optInt("mode"), af = e.optInt("af"), autoIso = e.optBoolean("auto_iso"),
            locked = e.optBoolean("locked"), selfie = e.optBoolean("selfie"),
            exposing = e.optBoolean("exposing"), holding = e.optBoolean("holding"), review = e.optBoolean("review"),
            following = e.optBoolean("following"), inSight = e.optBoolean("in_sight"),
            x = e.real("fx"), y = e.real("fy"),
            latency = if (e.isNull("latency")) null else e.optInt("latency"), fps = e.optInt("fps"),
        )
    }
}

/** How joining the space of the phone with the one of the game goes. */
data class Calibration(
    /** With a `device`, with the `code` on the monitor, or to `learn` where that code is. */
    val how: String,
    val state: State,
    val progress: Float = 0f,
    /** `no_device`, `tilt`, `turn`, `roll` or `hold_together`. */
    val hint: String? = null,
    /** Why it failed. */
    val why: String? = null,
    val millimeters: Float = 0f,
    /** What it was held with: `headset`, `controller` or `tracker`. */
    val device: String? = null,
    /** The code says that it was already there. */
    val same: Boolean = false,
    /** Placed with a controller, and where the code is came along with it: there is nothing to teach. */
    val code: Boolean = false,
) {
    enum class State { Moving, Done, Failed }

    /** The camera is looking for the code on the monitor. */
    val looking get() = how != "device" && state == State.Moving

    /** What to try after it. */
    val next get() = if (same || why == "unknown_code" || why == "moved_code") "device" else how

    companion object {
        fun of(e: JSONObject) = Calibration(
            how = e.optString("how"),
            state = when (e.optString("state")) {
                "done" -> State.Done
                "failed" -> State.Failed
                else -> State.Moving
            },
            progress = e.real("progress"),
            hint = e.text("hint"),
            why = e.text("why"),
            millimeters = e.real("error_mm"),
            device = e.text("device"),
            same = e.optBoolean("same"),
            code = e.optBoolean("code"),
        )
    }
}
