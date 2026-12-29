package app.vrcam.phone.ui

import android.content.Intent

/** What only the activity can do. */
interface Act {
    /** The user said no for good: only the settings of the phone can change it. */
    val cameraBlocked: Boolean
    fun askCamera()

    /** Asks whether this phone has ARCore. The answer goes to the phone. */
    fun checkAr()
    fun installAr()
    fun open(intent: Intent)
}
