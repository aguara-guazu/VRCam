package app.vrcam.phone.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.calculateTargetValue
import androidx.compose.animation.core.spring
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

/** What a dial goes through. */
class Scale(
    /** Notches after the first one. */
    val steps: Int,
    /** What is written, and at which notch. */
    val marks: List<Pair<Float, String>>,
    /** It stops at the notches; otherwise anywhere. */
    val stops: Boolean = true,
    /** From one notch to the next. */
    val gap: Dp = 13.dp,
)

/**
 * The dial of a lens: a scale that is dragged under a needle, with a notch the
 * finger feels at each step.
 */
@Composable
fun Dial(
    scale: Scale,
    /** Where the camera is, in notches: it goes there by itself while nobody touches it. */
    at: Float,
    label: String,
    value: String,
    onNotch: () -> Unit,
    onTurn: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val position = remember(scale) { Animatable(at.coerceIn(0f, scale.steps.toFloat())) }
    var held by remember(scale) { mutableStateOf(false) }
    var last by remember(scale) { mutableIntStateOf(notch(scale, at)) }
    val scope = rememberCoroutineScope()
    val tell by rememberUpdatedState(onTurn)
    val feel by rememberUpdatedState(onNotch)
    val measure = rememberTextMeasurer()

    fun moved(to: Float) {
        val now = notch(scale, to)
        if (now != last) {
            last = now
            feel()
            if (scale.stops) tell(to.roundToInt().toFloat())
        }
        if (!scale.stops) tell(to)
    }

    LaunchedEffect(at, held, scale) {
        if (held || position.isRunning) return@LaunchedEffect
        last = notch(scale, at)
        position.animateTo(at.coerceIn(0f, scale.steps.toFloat()), spring(stiffness = Spring.StiffnessMediumLow))
    }

    Spacer(
        modifier
            .fillMaxWidth()
            .height(56.dp)
            .semantics {
                contentDescription = label
                stateDescription = value
                progressBarRangeInfo = ProgressBarRangeInfo(at, 0f..scale.steps.toFloat(), if (scale.stops) scale.steps - 1 else 0)
                setProgress { tell(if (scale.stops) it.roundToInt().toFloat() else it); true }
            }
            .pointerInput(scale) {
                val gap = scale.gap.toPx()
                val end = scale.steps.toFloat()
                val decay = splineBasedDecay<Float>(this)
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    held = true
                    var now = position.value
                    scope.launch { position.snapTo(now) }
                    val speed = VelocityTracker()
                    speed.addPosition(down.uptimeMillis, down.position)
                    horizontalDrag(down.id) { change ->
                        speed.addPosition(change.uptimeMillis, change.position)
                        now = (now - change.positionChange().x / gap).coerceIn(0f, end)
                        change.consume()
                        val to = now
                        scope.launch { position.snapTo(to) }
                        moved(to)
                    }
                    // It goes on by itself and stops at a notch.
                    val far = decay.calculateTargetValue(0f, -speed.calculateVelocity().x) / gap
                    val free = (now + far).coerceIn(0f, end)
                    val goal = if (scale.stops) free.roundToInt().toFloat() else free
                    scope.launch {
                        position.animateTo(goal, spring(Spring.DampingRatioNoBouncy, Spring.StiffnessMediumLow)) { moved(this.value) }
                        held = false
                    }
                }
            }
            .drawWithCache {
                val texts = scale.marks.map { (where, text) -> where to measure.measure(text, Type.Small) }
                val gap = scale.gap.toPx()
                val (short, long) = 9.dp.toPx() to 16.dp.toPx()
                val thin = 1.5.dp.toPx()
                val floor = size.height - 2.dp.toPx()
                val written = texts.map { it.first.roundToInt() }.toSet()
                onDrawBehind {
                    val now = position.value
                    fun fade(x: Float) = (1.15f - abs(x - size.width / 2) / (size.width / 2)).coerceIn(0f, 1f)
                    if (scale.stops) {
                        for (i in 0..scale.steps) {
                            val x = size.width / 2 + (i - now) * gap
                            if (x !in 0f..size.width) continue
                            val color = if (i in written) Ink.Text else Ink.Muted
                            drawLine(color.copy(alpha = fade(x)), Offset(x, floor - if (i in written) long else short), Offset(x, floor), thin, StrokeCap.Round)
                        }
                    }
                    for ((where, text) in texts) {
                        val x = size.width / 2 + (where - now) * gap
                        if (x !in 0f..size.width) continue
                        if (!scale.stops) drawLine(Ink.Text.copy(alpha = fade(x)), Offset(x, floor - long), Offset(x, floor), thin, StrokeCap.Round)
                        val middle = Offset(x, floor - long - 16.dp.toPx())
                        drawText(text, Ink.Text.copy(alpha = fade(x)), middle - Offset(text.size.width / 2f, text.size.height / 2f))
                    }
                    val x = size.width / 2
                    drawLine(Ink.Accent, Offset(x, floor - 20.dp.toPx()), Offset(x, floor), 3.dp.toPx(), StrokeCap.Round)
                }
            },
    )
}

/** A number that changes when the finger has to feel something. */
private fun notch(scale: Scale, at: Float) = if (scale.stops) at.roundToInt() else scale.marks.count { it.first <= at }
