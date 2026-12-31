package app.vrcam.phone

import android.content.Context
import androidx.core.content.edit
import app.vrcam.phone.space.Tuning
import app.vrcam.phone.space.V3
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What the user prefers, and what the phone learned of its own sensors. */
class Settings(context: Context) {
    private val store = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    data class Choices(
        val vibrate: Boolean = true,
        /** The volume buttons shoot. */
        val buttons: Boolean = true,
        /** The button that shoots is at the left. */
        val left: Boolean = false,
        val grid: Boolean = false,
        val level: Boolean = true,
        /** The photos are kept on the phone too, as they are taken. */
        val keep: Boolean = false,
        /** Seconds. */
        val timer: Int = 0,
        /** The camera follows the phone without the shaking of the hand. */
        val steady: Boolean = false,
        /** While the phone is the camera, the screen of the one in the game can be touched too. */
        val touch: Boolean = false,
        /** ARCore says where the phone is, instead of the engine of the app. */
        val arcore: Boolean = false,
        /** The camera the engine uses, if it is not the first one. */
        val lens: String? = null,
        /** Looks for new versions by itself, once a day. */
        val updates: Boolean = true,
        /** The first steps were already taken. */
        val prepared: Boolean = false,
        val placed: Boolean = false,
    ) {
        /** The same on the screen of the camera in the game, where `values` is how it is now. */
        fun inGame(values: Map<String, Any>): Map<String, Any> = mapOf(
            "Timer" to TIMERS.indexOf(timer).coerceAtLeast(0),
            "UiGrid" to grid,
            "UiLevel" to level,
            "UiLeft" to left,
            "UiSteady" to steady,
            "UiTouch" to touch,
            "UiButtons" to buttons,
            "UiVibrate" to vibrate,
            "UiKeep" to keep,
        ).filter { (name, value) -> values[name] != value }

        /** What somebody changed on that screen, here too. */
        fun with(news: Map<String, Any>) = copy(
            timer = (news["Timer"] as? Number)?.let { TIMERS.getOrNull(it.toInt()) } ?: timer,
            grid = news["UiGrid"] as? Boolean ?: grid,
            level = news["UiLevel"] as? Boolean ?: level,
            left = news["UiLeft"] as? Boolean ?: left,
            steady = news["UiSteady"] as? Boolean ?: steady,
            touch = news["UiTouch"] as? Boolean ?: touch,
            buttons = news["UiButtons"] as? Boolean ?: buttons,
            vibrate = news["UiVibrate"] as? Boolean ?: vibrate,
            keep = news["UiKeep"] as? Boolean ?: keep,
        )
    }

    private val now = MutableStateFlow(
        Choices().run {
            copy(
                vibrate = store.getBoolean("vibrate", vibrate),
                buttons = store.getBoolean("buttons", buttons),
                left = store.getBoolean("left", left),
                grid = store.getBoolean("grid", grid),
                level = store.getBoolean("level", level),
                keep = store.getBoolean("keep", keep),
                timer = store.getInt("timer", timer),
                steady = store.getBoolean("steady", steady),
                touch = store.getBoolean("touch", touch),
                arcore = store.getBoolean("arcore", arcore),
                lens = store.getString("lens", lens),
                updates = store.getBoolean("updates", updates),
                prepared = store.getBoolean("prepared", prepared),
                placed = store.getBoolean("placed", placed),
            )
        },
    )
    val choices = now.asStateFlow()

    fun change(how: Choices.() -> Choices) {
        val new = now.value.how()
        now.value = new
        store.edit {
            putBoolean("vibrate", new.vibrate)
            putBoolean("buttons", new.buttons)
            putBoolean("left", new.left)
            putBoolean("grid", new.grid)
            putBoolean("level", new.level)
            putBoolean("keep", new.keep)
            putInt("timer", new.timer)
            putBoolean("steady", new.steady)
            putBoolean("touch", new.touch)
            putBoolean("arcore", new.arcore)
            putString("lens", new.lens)
            putBoolean("updates", new.updates)
            putBoolean("prepared", new.prepared)
            putBoolean("placed", new.placed)
        }
    }

    var tuning: Tuning?
        get() = if (!store.contains("delay")) null else {
            fun real(name: String) = store.getFloat(name, 0f).toDouble()
            Tuning(real("delay"), V3(real("still_x"), real("still_y"), real("still_z")))
        }
        set(value) = store.edit {
            if (value == null) return@edit
            putFloat("delay", value.delay.toFloat())
            putFloat("still_x", value.still.x.toFloat())
            putFloat("still_y", value.still.y.toFloat())
            putFloat("still_z", value.still.z.toFloat())
        }

    companion object {
        /** Seconds of the self-timer, by the value of `Timer` (VRCamSpec.TimerSeconds). */
        val TIMERS = listOf(0, 3, 5, 10, 20, 30)
    }
}
