package app.vrcam.phone.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Ar
import app.vrcam.phone.Calibration
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.link.LinkState
import app.vrcam.phone.space.RoomTracker.Learning
import app.vrcam.phone.space.Trouble
import kotlinx.coroutines.delay
import java.util.Locale

/** A step before being the camera: what to do at the left, how it goes at the right. */
@Composable
private fun Step(title: String, text: String?, side: @Composable () -> Unit, content: @Composable () -> Unit) {
    Row(
        Modifier
            .fillMaxSize()
            .background(Brush.horizontalGradient(0f to Ink.Back.copy(alpha = 0.94f), 0.42f to Ink.Back.copy(alpha = 0.86f), 0.7f to Color.Transparent))
            .windowInsetsPadding(WindowInsets.displayCutout),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f).fillMaxHeight(), Alignment.CenterStart) {
            Column(
                Modifier.verticalScroll(rememberScrollState()).padding(start = 32.dp, end = 16.dp, top = 24.dp, bottom = 24.dp).widthIn(max = 420.dp),
                Arrangement.spacedBy(12.dp),
            ) {
                Words(title, style = Type.Title)
                if (text != null) Words(text, color = Ink.Muted)
                content()
            }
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

/** One next to the other, or below it when it does not fit. */
@Composable
private fun Buttons(content: @Composable () -> Unit) =
    FlowRow(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp), Arrangement.spacedBy(10.dp)) { content() }

/** Reads the code the computer shows. */
@Composable
fun ConnectScreen(phone: Phone, act: Act) {
    val permitted by phone.permitted.collectAsState()
    val computer by phone.computer.collectAsState()
    val link by phone.link.collectAsState()
    val read = computer != null && link != null
    // Whoever comes from the camera to change of computer can go back.
    BackHandler(computer != null) { phone.next() }

    if (!permitted) {
        Step(stringResource(R.string.connect_permission_title), stringResource(R.string.connect_permission), {
            Sign(R.drawable.ic_scan, size = 120.dp, color = Ink.Line)
        }) {
            Buttons {
                val text = if (act.cameraBlocked) R.string.connect_open_settings else R.string.connect_allow
                WideButton(stringResource(text), main = true, onClick = act::askCamera)
            }
        }
        return
    }
    Step(stringResource(R.string.connect_title), stringResource(R.string.connect_text), { Target(read && link != LinkState.Refused) }) {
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
fun PrepareScreen(phone: Phone, act: Act) {
    val ar by phone.ar.collectAsState()
    val tracker by phone.tracker.collectAsState()
    val permitted by phone.permitted.collectAsState()
    val asked = lasting(Unit, 1500)

    if (!phone.hasSensors || ar == Ar.Never || tracker.trouble == Trouble.Failed && ar.sees && permitted && asked) {
        val text = if (phone.hasSensors) R.string.prepare_turning_text else R.string.prepare_no_sensors
        Step(stringResource(R.string.prepare_turning_title), stringResource(text), { Sign(R.drawable.ic_turn, size = 120.dp, color = Ink.Line) }) {
            Buttons { WideButton(stringResource(R.string.next), main = true, onClick = phone::next) }
        }
        return
    }
    if (ar == Ar.Missing || !permitted) {
        val (title, text) = if (permitted) R.string.prepare_install_title to R.string.prepare_install_text else R.string.connect_permission_title to R.string.connect_permission
        Step(stringResource(title), stringResource(text), { Sign(R.drawable.ic_scan, size = 120.dp, color = Ink.Line) }) {
            Buttons {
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
    // ARCore never says that it finished.
    val done = tracker.learning == Learning.Known || tracker.learning == null && enough
    LaunchedEffect(enough) { if (enough) phone.learned() }
    LaunchedEffect(done) {
        if (!done) return@LaunchedEffect
        phone.buzz.done()
        delay(1100)
        phone.next()
    }
    val finishing = tracker.learning == Learning.Finishing
    Step(stringResource(R.string.prepare_title), stringResource(if (finishing) R.string.prepare_finishing else R.string.prepare_text), {
        // Over the image, that may be anything: a window, a poster.
        Row(
            Modifier.background(Ink.Back.copy(alpha = 0.74f), RoundedCornerShape(20.dp)).padding(horizontal = 18.dp, vertical = 20.dp),
            Arrangement.spacedBy(18.dp),
        ) {
            if (finishing || tracker.learning == Learning.Known) {
                Part(R.drawable.ic_scan, stringResource(R.string.prepare_finished), if (done) 1f else tracker.finished.coerceAtMost(0.98f))
            } else {
                Part(R.drawable.ic_turn, stringResource(R.string.prepare_around), tracker.around)
                Part(R.drawable.ic_move, stringResource(R.string.prepare_moved), tracker.moved)
                Part(R.drawable.ic_phone, stringResource(if (tracker.learning == null) R.string.prepare_matched else R.string.prepare_sized), tracker.matched)
            }
        }
    }) {
        val trouble = tracker.trouble
        val lost = trouble == Trouble.Searching && tracker.learning == Learning.Going
        Box(Modifier.heightIn(min = 44.dp), Alignment.CenterStart) {
            when {
                done -> Words(stringResource(R.string.prepare_done), style = Type.Head, color = Ink.Good)
                trouble == Trouble.Starting -> Words(stringResource(words(trouble)))
                // The first steps, and not something wrong.
                trouble == Trouble.Still || trouble == Trouble.Aside -> Words(stringResource(words(trouble)), style = Type.Head, color = Ink.Accent)
                trouble != null && lasting(trouble, 600) -> Note(stringResource(if (lost) R.string.trouble_lost else words(trouble)))
            }
        }
        Buttons { WideButton(stringResource(R.string.skip), onClick = phone::next) }
    }
}

@Composable
private fun Part(@DrawableRes icon: Int, text: String, part: Float) {
    val done = part >= 1
    Column(Modifier.widthIn(max = 104.dp), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
        Ring(part, Modifier.size(72.dp), if (done) Ink.Good else Ink.Accent, 5.dp) {
            Sign(if (done) R.drawable.ic_check else icon, size = 28.dp, color = if (done) Ink.Good else Ink.Text)
        }
        Words(text, style = Type.Small, align = TextAlign.Center)
    }
}

/** Joins the space of the phone with the one of the headset. */
@Composable
fun PlaceScreen(phone: Phone, leaving: Boolean) {
    val status by phone.status.collectAsState()
    val calibration by phone.calibration.collectAsState()
    // While it goes away it shows what it was showing.
    val shown = remember { arrayOf(calibration) }
    if (!leaving) shown[0] = calibration
    val now = shown[0]
    BackHandler { if (now == null) phone.next() else phone.stopCalibration() }

    when {
        now?.state == Calibration.State.Moving && now.how == "device" ->
            Step(stringResource(R.string.place_device), stringResource(R.string.place_device_text), {
                Ring(now.progress, Modifier.size(250.dp), width = 6.dp) { Together(now.hint) }
            }) {
                Box(Modifier.heightIn(min = 44.dp), Alignment.CenterStart) {
                    now.hint?.let { Words(stringResource(hint(it)), style = Type.Head, color = if (it == "no_device" || it == "hold_together") Ink.Warn else Ink.Accent) }
                }
                Buttons { WideButton(stringResource(R.string.cancel), onClick = phone::stopCalibration) }
            }
        now?.state == Calibration.State.Moving ->
            Step(stringResource(if (now.how == "learn") R.string.place_learn_title else R.string.place_code), stringResource(R.string.place_look), { Ring(now.progress, Modifier.size(210.dp), width = 6.dp) }) {
                Buttons { WideButton(stringResource(R.string.cancel), onClick = phone::stopCalibration) }
            }
        now?.state == Calibration.State.Failed ->
            Step(stringResource(R.string.failed_title), stringResource(failed(now.why)), { Sign(R.drawable.ic_alert, size = 120.dp, color = Ink.Warn) }) {
                Buttons {
                    WideButton(stringResource(if (now.next == now.how) R.string.retry else R.string.place_device), main = true) { phone.calibrate(now.next) }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        now?.state == Calibration.State.Done && now.how == "device" && !now.code ->
            Step(
                stringResource(R.string.place_done_error, String.format(Locale.ROOT, "%.1f", now.millimeters)), null,
                { Sign(R.drawable.ic_check, size = 120.dp, color = Ink.Good) },
            ) {
                Words(stringResource(R.string.place_learn_title), Modifier.padding(top = 8.dp), Type.Head)
                Words(stringResource(R.string.place_learn_text), color = Ink.Muted)
                Buttons {
                    WideButton(stringResource(R.string.place_learn), main = true, icon = R.drawable.ic_scan) { phone.calibrate("learn") }
                    WideButton(stringResource(R.string.place_later), onClick = phone::next)
                }
            }
        now?.state == Calibration.State.Done && now.same ->
            Step(stringResource(R.string.place_same), stringResource(R.string.place_same_text), { Sign(R.drawable.ic_headset, size = 120.dp, color = Ink.Line) }) {
                Buttons {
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
            Step(said, null, { Sign(R.drawable.ic_check, size = 120.dp, color = Ink.Good) }) {}
        }
        status != null && status?.headset != true ->
            Step(stringResource(R.string.place_title), stringResource(R.string.place_no_headset), { Sign(R.drawable.ic_headset, size = 120.dp, color = Ink.Line) }) {
                Buttons { WideButton(stringResource(R.string.next), main = true, onClick = phone::next) }
            }
        else -> {
            val best = status?.best ?: "device"
            Step(stringResource(R.string.place_title), stringResource(R.string.place_text), { Together(null) }) {
                Words(stringResource(if (best == "code") R.string.place_code_text else R.string.place_device_text))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Sign(R.drawable.ic_headset, size = 20.dp, color = Ink.Accent)
                    Words(stringResource(R.string.place_awake) + " " + stringResource(R.string.place_start_button), style = Type.Small, color = Ink.Muted)
                }
                Buttons {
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

private fun hint(name: String) = when (name) {
    "no_device" -> R.string.hint_no_device
    "tilt" -> R.string.hint_tilt
    "turn" -> R.string.hint_turn
    "roll" -> R.string.hint_roll
    else -> R.string.hint_hold_together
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

/** The phone and the controller held together, moving the way they have to. */
@Composable
private fun Together(hint: String?) {
    val swing by rememberInfiniteTransition(label = "together").animateFloat(-1f, 1f, infiniteRepeatable(tween(900), RepeatMode.Reverse), label = "swing")
    AnimatedContent(hint, contentAlignment = Alignment.Center, label = "hint") { way ->
        Box(
            Modifier.size(190.dp).graphicsLayer {
                cameraDistance = 14f
                when (way) {
                    "tilt" -> rotationX = swing * 38
                    "turn" -> rotationY = swing * 42
                    "roll" -> rotationZ = swing * 30
                    "hold_together", "no_device" -> translationX = swing * 5.dp.toPx()
                }
            },
            Alignment.Center,
        ) {
            Box(
                Modifier.size(170.dp, 84.dp).background(Ink.Panel, RoundedCornerShape(14.dp)).border(3.dp, Ink.Text, RoundedCornerShape(14.dp)),
                Alignment.TopStart,
            ) { Spacer(Modifier.padding(14.dp).size(14.dp).border(3.dp, Ink.Accent, CircleShape)) }
            Box(Modifier.height(74.dp).background(Ink.Back.copy(alpha = 0.7f), CircleShape).padding(8.dp), Alignment.Center) {
                Sign(R.drawable.ic_controller, size = 58.dp, color = if (way == "no_device") Ink.Warn else Ink.Accent)
            }
        }
    }
}
