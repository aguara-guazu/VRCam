package app.vrcam.phone

import app.vrcam.phone.ui.Knob
import org.junit.Assert.assertEquals
import org.junit.Test

/** What the phone and the screen of the camera in the game tell each other. */
class SettingsTest {
    private val choices = Settings.Choices(timer = 10, grid = true, level = true)

    @Test
    fun `only what is different is changed in the game`() {
        val same = mapOf(
            "Timer" to 3, "UiGrid" to true, "UiLevel" to true, "UiLeft" to false, "UiSteady" to false,
            "UiTouch" to false, "UiButtons" to true, "UiVibrate" to true, "UiKeep" to false,
        )
        assertEquals(same, choices.inGame(emptyMap()))
        assertEquals(mapOf("Timer" to 3), choices.inGame(same + ("Timer" to 0)))
        assertEquals(mapOf("UiTouch" to true), choices.copy(touch = true).inGame(same))
        assertEquals(emptyMap<String, Any>(), choices.inGame(same))
    }

    @Test
    fun `what is changed in the game is changed here`() {
        val news = mapOf(
            "Timer" to 5, "UiGrid" to false, "UiLevel" to false, "UiLeft" to true, "UiSteady" to true,
            "UiTouch" to true, "UiButtons" to false, "UiVibrate" to false, "UiKeep" to true,
        )
        val other = Settings.Choices(timer = 30, grid = false, level = false, left = true, steady = true, touch = true, buttons = false, vibrate = false, keep = true)
        assertEquals(other, choices.with(news))
        // Neither what says nothing of it nor a value that does not exist.
        assertEquals(choices, choices.with(mapOf("Zoom" to 0.5, "Timer" to 9)))
        for (change in listOf(choices, choices.copy(timer = 0, level = false), choices.copy(touch = true), other)) assertEquals(change, choices.with(change.inGame(emptyMap())))
    }

    @Test
    fun `each dial has the number of the same one in the game`() {
        // VRCamSpec.Dials and OpenMode
        val order = listOf("Zoom", "Shutter", "Aperture", "ISO", "EVComp", "Focus", "Mode")
        assertEquals(order.withIndex().associate { it.value to it.index + 1 }, Knob.entries.filter { it.open != null }.associate { it.param to it.open })
    }
}
