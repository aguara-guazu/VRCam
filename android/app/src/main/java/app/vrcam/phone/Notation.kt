package app.vrcam.phone

import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * The settings of the camera as photographers write them, and the numbers the
 * game keeps them as: each one goes from 0 to 1, in steps of a third of a stop.
 * They match `VRCamSpec.cs`.
 */
object Notation {
    val shutters = listOf(
        "30\"", "25\"", "20\"", "15\"", "13\"", "10\"", "8\"", "6\"", "5\"", "4\"", "3.2\"", "2.5\"", "2\"", "1.6\"", "1.3\"", "1\"",
        "0.8\"", "0.6\"", "0.5\"", "0.4\"", "0.3\"", "1/4", "1/5", "1/6", "1/8", "1/10", "1/13", "1/15", "1/20", "1/25", "1/30", "1/40",
        "1/50", "1/60", "1/80", "1/100", "1/125", "1/160", "1/200", "1/250", "1/320", "1/400", "1/500", "1/640", "1/800", "1/1000",
        "1/1250", "1/1600", "1/2000", "1/2500", "1/3200", "1/4000", "1/5000", "1/6400", "1/8000",
    )

    /** The first one is number 3. */
    val apertures = listOf(
        "1.4", "1.6", "1.8", "2.0", "2.2", "2.5", "2.8", "3.2", "3.5", "4.0", "4.5", "5.0", "5.6", "6.3", "7.1", "8.0", "9.0", "10", "11",
        "13", "14", "16", "18", "20", "22",
    )
    val isos = listOf(
        "50", "64", "80", "100", "125", "160", "200", "250", "320", "400", "500", "640", "800", "1000", "1250", "1600", "2000", "2500",
        "3200", "4000", "5000", "6400", "8000", "10000", "12800", "16000", "20000", "25600", "32000", "40000", "51200", "64000", "80000",
        "102400",
    )

    fun shutter(index: Int) = shutters.getOrElse(index) { "—" }
    fun aperture(index: Int) = apertures.getOrElse(index - 3) { "—" }
    fun iso(index: Int) = isos.getOrElse(index) { "—" }

    /** Stops, in thirds: "+1.3". */
    fun stops(ev: Float): String {
        val thirds = (ev * 3).roundToInt()
        if (thirds == 0) return "±0"
        val tenths = (abs(thirds) * 10 / 3f).roundToInt()
        return (if (thirds > 0) "+" else "−") + "${tenths / 10}.${tenths % 10}"
    }

    fun millimeters(focal: Float) = "${focal.roundToInt()}"

    fun distance(meters: Float) = when {
        !meters.isFinite() || meters >= 100 -> "∞"
        meters >= 10 -> "${meters.roundToInt()} m"
        else -> "%.1f m".format(java.util.Locale.ROOT, meters)
    }

    private const val WIDEST = 16f
    private const val REACH = 12.5f

    fun focal(zoom: Float) = WIDEST * REACH.pow(zoom.coerceIn(0f, 1f))
    fun zoom(focal: Float) = (ln(focal / WIDEST) / ln(REACH)).coerceIn(0f, 1f)

    /** Opening two fingers this much, from that zoom. */
    fun pinched(zoom: Float, by: Float) = zoom(focal(zoom) * by)

    /** Meters the lens is focused at, by hand. */
    fun focused(value: Float) = (4f * (1 - value)).let { if (it < 0.01f) Float.POSITIVE_INFINITY else 1 / it }
}
