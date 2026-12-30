package app.vrcam.phone.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Ar
import app.vrcam.phone.Calibration
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.link.LinkState
import app.vrcam.phone.space.RoomTracker.Learning
import app.vrcam.phone.space.TrackerState
import app.vrcam.phone.space.Trouble
import java.util.Locale
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.delay

/**
 * A step before being the camera: what to do and how it goes. It says and shows the same however
 * the phone is held, and only its place changes: standing up, what is pointed at is above and what
 * is touched is where the thumb is.
 */
@Composable
private fun Step(place: Place, title: String, text: String?, side: @Composable () -> Unit, content: @Composable () -> Unit) {
    val words = @Composable { modifier: Modifier ->
        Column(modifier, Arrangement.spacedBy(12.dp)) {
            Words(title, style = Type.Title)
            if (text != null) Words(text, color = Ink.Muted)
            content()
        }
    }
    if (place.standing) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val most = maxHeight * 0.62f
            val shade = with(LocalDensity.current) { 44.dp.toPx() }
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f).fillMaxWidth().windowInsetsPadding(place.cutout), Alignment.Center) { side() }
                words(
                    Modifier
                        .fillMaxWidth()
                        .background(Brush.verticalGradient(listOf(Color.Transparent, Ink.Back.copy(alpha = 0.9f)), endY = shade))
                        .windowInsetsPadding(place.cutout.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
                        .heightIn(max = most)
                        .verticalScroll(rememberScrollState())
                        .padding(start = 24.dp, end = 24.dp, top = 44.dp, bottom = 40.dp),
                )
            }
        }
        return
    }
    Row(
        Modifier
            .fillMaxSize()
            .background(Brush.horizontalGradient(0f to Ink.Back.copy(alpha = 0.94f), 0.42f to Ink.Back.copy(alpha = 0.86f), 0.7f to Color.Transparent))
            .windowInsetsPadding(place.cutout),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f).fillMaxHeight(), Alignment.CenterStart) {
            words(Modifier.verticalScroll(rememberScrollState()).padding(start = 32.dp, end = 16.dp, top = 24.dp, bottom = 24.dp).widthIn(max = 420.dp))
        }
        Box(Modifier.weight(1f).fillMaxHeight(), Alignment.Center) { side() }
    }
}

@Composable
private fun Note(text: String, color: Color = Ink.Warn) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Sign(R.drawable.ic_alert, size = 20.dp, color = color)
        Words(text)
    }
}

/** One next to the other, or below it when it does not fit. Standing up, one below the other and as wide as the screen. */
@Composable
private fun Buttons(place: Place, content: @Composable () -> Unit) {
    if (!place.standing) {
        FlowRow(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp), Arrangement.spacedBy(10.dp)) { content() }
        return
    }
    Layout(content, Modifier.padding(top = 8.dp)) { inside, constraints ->
        val all = inside.map { it.measure(Constraints.fixedWidth(constraints.maxWidth)) }
        val gap = 10.dp.roundToPx()
        layout(constraints.maxWidth, all.sumOf { it.height + gap } - if (all.isEmpty()) 0 else gap) {
            var y = 0
            for (one in all) {
                one.place(0, y)
                y += one.height + gap
            }
        }
    }
}

/** Reads the code the computer shows. */
@Composable
fun ConnectScreen(phone: Phone, act: Act, place: Place) {
    val permitted by phone.permitted.collectAsState()
    val computer by phone.computer.collectAsState()
    val link by phone.link.collectAsState()
    val read = computer != null && link != null
    // Whoever comes from the camera to change of computer can go back.
    BackHandler(computer != null) { phone.next() }

    if (!permitted) {
        Step(place, stringResource(R.string.connect_permission_title), stringResource(R.string.connect_permission), {
            Sign(R.drawable.ic_scan, size = 120.dp, color = Ink.Line)
        }) {
            Buttons(place) {
                val text = if (act.cameraBlocked) R.string.connect_open_settings else R.string.connect_allow
                WideButton(stringResource(text), main = true, onClick = act::askCamera)
            }
        }
        return
    }
    Step(place, stringResource(R.string.connect_title), stringResource(R.string.connect_text), { Target(read && link != LinkState.Refused) }) {
        when {
            link == LinkState.Refused -> Note(stringResource(R.string.connect_refused), Ink.Bad)
            read && lasting(computer, 7000) -> Note(stringResource(R.string.connect_waiting))
            read -> Words(stringResource(R.string.connect_found), color = Ink.Good)
        }
    }
}

/** Four corners around the code. */
@Composable
private fun Target(found: Boolean) {
    val breath by rememberInfiniteTransition(label = "target").animateFloat(1f, 0.94f, infiniteRepeatable(tween(900), RepeatMode.Reverse), label = "breath")
    Canvas(Modifier.size(220.dp)) {
        val color = if (found) Ink.Good else Ink.Accent
        val half = size.width / 2 * if (found) 0.9f else breath
        val arm = 34.dp.toPx()
        for (x in listOf(-1f, 1f)) for (y in listOf(-1f, 1f)) {
            val corner = center + Offset(x * half, y * half)
            drawLine(color, corner, corner - Offset(x * arm, 0f), 4.dp.toPx(), StrokeCap.Round)
            drawLine(color, corner, corner - Offset(0f, y * arm), 4.dp.toPx(), StrokeCap.Round)
        }
    }
}

/** The phone learns the room, and how its own camera and sensors are. */
@Composable
fun PrepareScreen(phone: Phone, act: Act, place: Place) {
    val ar by phone.ar.collectAsState()
    val tracker by phone.tracker.collectAsState()
    val permitted by phone.permitted.collectAsState()
    val asked = lasting(Unit, 1500)

    if (!phone.hasSensors || ar == Ar.Never || tracker.trouble == Trouble.Failed && ar.sees && permitted && asked) {
        val text = if (phone.hasSensors) R.string.prepare_turning_text else R.string.prepare_no_sensors
        Step(place, stringResource(R.string.prepare_turning_title), stringResource(text), { Sign(R.drawable.ic_turn, size = 120.dp, color = Ink.Line) }) {
            Buttons(place) { WideButton(stringResource(R.string.next), main = true, onClick = phone::next) }
        }
        return
    }
    if (ar == Ar.Missing || !permitted) {
        val (title, text) = if (permitted) R.string.prepare_install_title to R.string.prepare_install_text else R.string.connect_permission_title to R.string.connect_permission
        Step(place, stringResource(title), stringResource(text), { Sign(R.drawable.ic_scan, size = 120.dp, color = Ink.Line) }) {
            Buttons(place) {
                if (permitted) {
                    WideButton(stringResource(R.string.prepare_install), main = true, onClick = act::installAr)
                } else {
                    WideButton(stringResource(if (act.cameraBlocked) R.string.connect_open_settings else R.string.connect_allow), main = true, onClick = act::askCamera)
                }
                WideButton(stringResource(R.string.skip), onClick = phone::next)
            }
        }
        return
    }

    val enough = tracker.around >= 1 && tracker.moved >= 1 && tracker.matched >= 1
    val done = ask(tracker) == Ask.Done
    LaunchedEffect(enough) { if (enough) phone.learned() }
    LaunchedEffect(done) {
        if (!done) return@LaunchedEffect
        phone.buzz.done()
        // For the light to go over what was scanned.
        delay(1700)
        phone.next()
    }
    val ask = ask(tracker)
    val before = remember { arrayOf(ask) }
    LaunchedEffect(ask) {
        // Whoever does it looks at the room: the hand knows that there is something else to do.
        if (ask > before[0] && ask != Ask.Done) phone.buzz.press()
        before[0] = ask
    }
    val again = lately(tracker.restarts, 6000)
    val trouble = tracker.trouble?.takeIf { it != Trouble.Starting && it != Trouble.Still && it != Trouble.Aside }
    val warned = trouble != null && lasting(trouble, 600)
    val said = when {
        ask == Ask.Done -> ask.text
        again -> R.string.prepare_again
        warned && trouble == Trouble.Searching && tracker.learning == Learning.Going -> R.string.trouble_lost
        warned -> words(trouble)
        else -> ask.text
    }
    // The room is what is looked at: what is known of it is drawn there (`Stars`), and only what to do is said.
    Box(Modifier.fillMaxSize().windowInsetsPadding(place.cutout)) {
        val could = could(tracker)
        Words(
            stringResource(if (could) R.string.prepare_enough else R.string.skip),
            Modifier
                .align(Alignment.TopEnd)
                .padding(12.dp)
                .clip(CircleShape)
                .background(Ink.Back.copy(alpha = 0.55f))
                .clickable(role = Role.Button, onClick = if (could) phone::learned else phone::next)
                .padding(horizontal = 20.dp, vertical = 14.dp),
        )
        if (ask == Ask.Around && said == ask.text) {
            Toward(tracker.side, Modifier.align(if (tracker.side < 0) Alignment.CenterStart else Alignment.CenterEnd).padding(20.dp))
        }
        Guide(ask, stringResource(said), said != ask.text, learned(tracker), Modifier.align(Alignment.BottomCenter).padding(24.dp, if (place.standing) 56.dp else 24.dp))
    }
}

/** What to do, with the movement; how much is done goes around it. */
@Composable
private fun Guide(ask: Ask, text: String, warning: Boolean, part: Float, modifier: Modifier) {
    val done = ask == Ask.Done
    val shown by animateFloatAsState(part.coerceIn(0f, 1f), tween(400), label = "part")
    val color by animateColorAsState(if (done) Ink.Good else Ink.Accent, label = "color")
    Box(
        modifier
            .widthIn(max = 420.dp)
            .background(Ink.Back.copy(alpha = 0.72f), RoundedCornerShape(ROUND))
            .drawWithCache {
                val line = 3.dp.toPx()
                val round = ROUND.toPx() - line / 2
                // From the middle of the top, as a clock.
                val (left, top, right, bottom) = listOf(line / 2, line / 2, size.width - line / 2, size.height - line / 2)
                val around = Path().apply {
                    moveTo(size.width / 2, top)
                    arcTo(Rect(right - 2 * round, top, right, top + 2 * round), -90f, 90f, false)
                    arcTo(Rect(right - 2 * round, bottom - 2 * round, right, bottom), 0f, 90f, false)
                    arcTo(Rect(left, bottom - 2 * round, left + 2 * round, bottom), 90f, 90f, false)
                    arcTo(Rect(left, top, left + 2 * round, top + 2 * round), 180f, 90f, false)
                    close()
                }
                val measure = PathMeasure().apply { setPath(around, false) }
                val some = Path()
                onDrawBehind {
                    drawPath(around, Ink.Line.copy(alpha = 0.8f), style = Stroke(line))
                    some.reset()
                    measure.getSegment(0f, measure.length * shown, some)
                    if (shown > 0) drawPath(some, color, style = Stroke(line, cap = StrokeCap.Round))
                }
            },
    ) {
        AnimatedContent(
            Triple(ask, text, warning), Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            { (fadeIn(tween(220, 90)) togetherWith fadeOut(tween(90))).using(SizeTransform(false)) }, Alignment.Center, "guide",
        ) { (ask, text, warning) ->
            Row(Modifier.heightIn(min = ROUND * 2).padding(start = 14.dp, end = 26.dp, top = 8.dp, bottom = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Shown(ask)
                Words(text, Modifier.weight(1f, fill = false), Type.Head, if (ask == Ask.Done) Ink.Good else if (warning) Ink.Warn else Ink.Text)
            }
        }
    }
}

private val ROUND = 38.dp

/** Where there is something left to look at: `side` is -1 at the left and 1 at the right. */
@Composable
private fun Toward(side: Int, modifier: Modifier) {
    val time by rememberInfiniteTransition(label = "toward").animateFloat(0f, 1f, infiniteRepeatable(tween(1200, easing = LinearEasing)), label = "time")
    Row(modifier.graphicsLayer { scaleX = if (side < 0) -1f else 1f }) {
        for (i in 0..2) Sign(R.drawable.ic_next, Modifier.graphicsLayer { alpha = 0.15f + 0.85f * (0.5f + 0.5f * cos((time - i * 0.22f) * 2 * PI).toFloat()) }, 34.dp)
    }
}

/** What is asked of whoever shows the room to the phone, one thing at a time. */
internal enum class Ask(@param:StringRes val text: Int) {
    Still(R.string.trouble_still),
    Aside(R.string.prepare_moved),
    Around(R.string.prepare_around),
    Swing(R.string.prepare_sized),
    Wait(R.string.prepare_finishing),
    Done(R.string.prepare_done),
}

/** The first thing that is missing: what was done meanwhile something else was asked is not asked. */
internal fun ask(tracker: TrackerState) = when {
    tracker.learning == Learning.Known -> Ask.Done
    tracker.learning == Learning.Finishing -> Ask.Wait
    tracker.trouble == Trouble.Starting || tracker.trouble == Trouble.Still -> Ask.Still
    tracker.moved < 1 -> Ask.Aside
    tracker.around < 1 -> Ask.Around
    tracker.matched < 1 -> Ask.Swing
    // ARCore never says that it finished.
    else -> if (tracker.learning == null) Ask.Done else Ask.Wait
}

/**
 * Whoever cannot turn all the way around, for being sitting or next to a wall, can keep what
 * was seen: what is left is learned as it comes into sight, not as well.
 */
internal fun could(tracker: TrackerState) = tracker.learning == Learning.Going && tracker.moved >= 1 && tracker.matched >= 1 && tracker.around in 0.4f..<1f

/** All of it in a single number, from 0 to 1. */
internal fun learned(tracker: TrackerState): Float {
    val shown = 0.2f * tracker.moved + 0.6f * tracker.around + 0.2f * tracker.matched
    return when (tracker.learning) {
        null -> shown
        Learning.Going -> shown * 0.8f
        Learning.Finishing -> 0.8f + 0.19f * tracker.finished
        Learning.Known -> 1f
    }
}

/** The movement that is asked, as somebody else would show it. */
@Composable
private fun Shown(ask: Ask) {
    Box(Modifier.size(60.dp), Alignment.Center) {
        if (ask >= Ask.Wait) {
            Sign(if (ask == Ask.Done) R.drawable.ic_check else R.drawable.ic_scan, size = 34.dp, color = if (ask == Ask.Done) Ink.Good else Ink.Accent)
            return@Box
        }
        val time by rememberInfiniteTransition(label = "shown").animateFloat(0f, 2f, infiniteRepeatable(tween(4400, easing = LinearEasing)), label = "time")
        Handset(
            50.dp,
            Modifier.graphicsLayer {
                cameraDistance = 10f
                val swing = sin(time * 2 * PI).toFloat()
                when {
                    ask == Ask.Still -> alpha = 0.8f + 0.2f * swing
                    ask == Ask.Aside -> translationX = swing * 16.dp.toPx()
                    ask == Ask.Around -> {
                        rotationY = swing * 58
                        translationX = swing * 7.dp.toPx()
                    }
                    time < 1 -> {
                        rotationZ = swing * 26
                        translationX = swing * 6.dp.toPx()
                    }
                    else -> {
                        rotationX = swing * 44
                        translationY = swing * 4.dp.toPx()
                    }
                }
            },
        )
    }
}

/** A phone, always the same one. */
@Composable
private fun Handset(height: Dp, modifier: Modifier = Modifier) {
    val (shape, line) = RoundedCornerShape(height * 0.085f) to maxOf(height * 0.018f, 2.dp)
    Box(modifier.size(height * 0.5f, height).background(Ink.Panel, shape).border(line, Ink.Text, shape), Alignment.TopEnd) {
        Spacer(Modifier.padding(height * 0.085f).size(height * 0.085f).border(line, Ink.Accent, CircleShape))
    }
}

/** Whether something counted one more a moment ago. */
@Composable
private fun lately(count: Int, millis: Long): Boolean {
    var now by remember { mutableStateOf(false) }
    val first = remember { count }
    LaunchedEffect(count) {
        now = count > first
        delay(millis)
        now = false
    }
    return now
}

/** Joins the space of the phone with the one of the headset. */
@Composable
fun PlaceScreen(phone: Phone, place: Place, leaving: Boolean) {
    val status by phone.status.collectAsState()
    val calibration by phone.calibration.collectAsState()
    // While it goes away it shows what it was showing.
    val shown = remember { arrayOf(calibration) }
    if (!leaving) shown[0] = calibration
    val now = shown[0]
    // The companion also says which turn is missing. That depends on how the phone is held, and
    // what is asked does not: always the three of them, that are enough in any position.
    val warning = now?.hint?.takeIf { it == "no_device" || it == "hold_together" }
    BackHandler { if (now == null) phone.next() else phone.stopCalibration() }

    when {
        now?.state == Calibration.State.Moving && now.how == "device" ->
            Step(place, stringResource(R.string.place_device), stringResource(R.string.place_device_text), {
                Ring(now.progress, Modifier.size(250.dp), width = 6.dp) { Together(moving = true, warning) }
            }) {
                Box(Modifier.heightIn(min = 44.dp), Alignment.CenterStart) {
                    Words(stringResource(words(warning)), style = Type.Head, color = if (warning != null) Ink.Warn else Ink.Accent)
                }
                Buttons(place) { WideButton(stringResource(R.string.cancel), onClick = phone::stopCalibration) }
            }
        now?.state == Calibration.State.Moving ->
            Step(place, stringResource(if (now.how == "learn") R.string.place_learn_title else R.string.place_code), stringResource(R.string.place_look), { Ring(now.progress, Modifier.size(210.dp), width = 6.dp) }) {
                Buttons(place) { WideButton(stringResource(R.string.cancel), onClick = phone::stopCalibration) }
            }
        now?.state == Calibration.State.Failed ->
            Step(place, stringResource(R.string.failed_title), stringResource(failed(now.why)), { Sign(R.drawable.ic_alert, size = 120.dp, color = Ink.Warn) }) {
                Buttons(place) {
                    WideButton(stringResource(if (now.next == now.how) R.string.retry else R.string.place_device), main = true) { phone.calibrate(now.next) }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        now?.state == Calibration.State.Done && now.how == "device" && !now.code ->
            Step(
                place, stringResource(R.string.place_done_error, String.format(Locale.ROOT, "%.1f", now.millimeters)), null,
                { Sign(R.drawable.ic_check, size = 120.dp, color = Ink.Good) },
            ) {
                Words(stringResource(R.string.place_learn_title), Modifier.padding(top = 8.dp), Type.Head)
                Words(stringResource(R.string.place_learn_text), color = Ink.Muted)
                Buttons(place) {
                    WideButton(stringResource(R.string.place_learn), main = true, icon = R.drawable.ic_scan) { phone.calibrate("learn") }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        now?.state == Calibration.State.Done && now.same ->
            Step(place, stringResource(R.string.place_same), stringResource(R.string.place_same_text), { Sign(R.drawable.ic_headset, size = 120.dp, color = Ink.Line) }) {
                Buttons(place) {
                    WideButton(stringResource(R.string.place_device), main = true, icon = R.drawable.ic_controller) { phone.calibrate(now.next) }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        now?.state == Calibration.State.Done -> {
            LaunchedEffect(Unit) {
                delay(1500)
                phone.next()
            }
            val said = when (now.how) {
                "learn" -> stringResource(R.string.place_learned)
                "device" -> stringResource(R.string.place_done_error, String.format(Locale.ROOT, "%.1f", now.millimeters))
                else -> stringResource(R.string.place_done)
            }
            Step(place, said, null, { Sign(R.drawable.ic_check, size = 120.dp, color = Ink.Good) }) {}
        }
        status != null && status?.headset != true ->
            Step(place, stringResource(R.string.place_title), stringResource(R.string.place_no_headset), { Sign(R.drawable.ic_headset, size = 120.dp, color = Ink.Line) }) {
                Buttons(place) { WideButton(stringResource(R.string.next), main = true, onClick = phone::next) }
            }
        else -> {
            val best = status?.best ?: "device"
            Step(place, stringResource(R.string.place_title), stringResource(R.string.place_text), { Together() }) {
                Words(stringResource(if (best == "code") R.string.place_code_text else R.string.place_device_text))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Sign(R.drawable.ic_headset, size = 20.dp, color = Ink.Accent)
                    Words(stringResource(R.string.place_awake) + " " + stringResource(R.string.place_start_button), style = Type.Small, color = Ink.Muted)
                }
                Buttons(place) {
                    if (status?.code == true) {
                        val code = @Composable { WideButton(stringResource(R.string.place_code), main = best == "code", icon = R.drawable.ic_scan) { phone.calibrate("code") } }
                        val device = @Composable { WideButton(stringResource(R.string.place_device), main = best == "device", icon = R.drawable.ic_controller) { phone.calibrate("device") } }
                        if (best == "code") { code(); device() } else { device(); code() }
                    } else {
                        WideButton(stringResource(R.string.place_start), main = true, icon = R.drawable.ic_controller) { phone.calibrate("device") }
                    }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        }
    }
}

private fun words(warning: String?) = when (warning) {
    "no_device" -> R.string.hint_no_device
    "hold_together" -> R.string.hint_hold_together
    else -> R.string.hint_move
}

private fun failed(why: String?) = when (why) {
    "no_device" -> R.string.failed_no_device
    "hold_together" -> R.string.failed_hold_together
    "unknown_code" -> R.string.failed_unknown_code
    "not_seen" -> R.string.failed_not_seen
    "moved_code" -> R.string.failed_moved_code
    "closed" -> R.string.failed_closed
    else -> R.string.failed_more
}

/** The phone and the controller held together, moving in the three ways one after the other. */
@Composable
private fun Together(moving: Boolean = false, warning: String? = null) {
    val time by rememberInfiniteTransition(label = "together").animateFloat(0f, 3f, infiniteRepeatable(tween(5400, easing = LinearEasing)), label = "time")
    Box(
        Modifier.size(190.dp).graphicsLayer {
            if (!moving) return@graphicsLayer
            cameraDistance = 14f
            val swing = sin(time * 2 * PI).toFloat()
            when {
                warning != null -> translationX = swing * 5.dp.toPx()
                time < 1 -> rotationX = swing * 38
                time < 2 -> rotationY = swing * 42
                else -> rotationZ = swing * 30
            }
        },
        Alignment.Center,
    ) {
        Handset(170.dp)
        Box(Modifier.height(74.dp).background(Ink.Back.copy(alpha = 0.7f), CircleShape).padding(8.dp), Alignment.Center) {
            Sign(R.drawable.ic_controller, size = 58.dp, color = if (warning == "no_device") Ink.Warn else Ink.Accent)
        }
    }
}
