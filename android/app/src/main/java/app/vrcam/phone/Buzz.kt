package app.vrcam.phone

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager

/** What the hand feels. Whoever wears the headset does not see the screen. */
class Buzz(context: Context, private val wanted: () -> Boolean) {
    private val vibrator: Vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        context.getSystemService(VibratorManager::class.java).defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Vibrator::class.java)
    }

    private fun play(effect: VibrationEffect) {
        if (wanted() && vibrator.hasVibrator()) vibrator.vibrate(effect)
    }

    /** One notch of a dial. */
    fun notch() = play(VibrationEffect.createPredefined(VibrationEffect.EFFECT_TICK))
    fun press() = play(VibrationEffect.createPredefined(VibrationEffect.EFFECT_CLICK))
    fun shot() = play(VibrationEffect.createPredefined(VibrationEffect.EFFECT_HEAVY_CLICK))
    fun focused() = play(VibrationEffect.createPredefined(VibrationEffect.EFFECT_DOUBLE_CLICK))

    /** It starts: now is when to move. */
    fun begin() = play(VibrationEffect.createOneShot(90, VibrationEffect.DEFAULT_AMPLITUDE))
    fun done() = play(VibrationEffect.createWaveform(longArrayOf(0, 90, 90, 90), -1))
    fun failed() = play(VibrationEffect.createOneShot(600, VibrationEffect.DEFAULT_AMPLITUDE))
}
