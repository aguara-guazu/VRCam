package app.vrcam.phone.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The colors of the companion: they are the two halves of the same thing. */
object Ink {
    /** The same as the one of `Portal`, around the image. */
    val Back = Color(0xFF080809)
    val Panel = Color(0xFF1D2026)
    val Well = Color(0xFF101215)
    val Line = Color(0xFF2E333C)
    val Text = Color(0xFFE8EAED)
    val Muted = Color(0xFF9AA0A6)
    val Faint = Color(0xFF6F757C)
    val Accent = Color(0xFFF2A33A)
    val OnAccent = Color(0xFF1A1206)
    val Good = Color(0xFF3FB950)
    val Warn = Color(0xFFD29922)
    val Bad = Color(0xFFF85149)
    val Button = Color(0xFF2A2E36)
}

object Type {
    /** Lines about as long, and in Japanese without cutting a word in two. */
    private val lines = LineBreak(LineBreak.Strategy.Balanced, LineBreak.Strictness.Strict, LineBreak.WordBreak.Phrase)
    val Title = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold, lineBreak = lines)
    val Head = TextStyle(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold, lineBreak = lines)
    val Body = TextStyle(fontSize = 15.sp, lineHeight = 21.sp, lineBreak = lines)
    val Small = TextStyle(fontSize = 13.sp, lineHeight = 18.sp, lineBreak = lines)

    /** Numbers that change in place: all the figures are as wide. */
    val Value = TextStyle(fontSize = 16.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium, fontFeatureSettings = "tnum")
    val Large = TextStyle(fontSize = 26.sp, lineHeight = 30.sp, fontWeight = FontWeight.SemiBold, fontFeatureSettings = "tnum")
}

@Composable
fun Theme(content: @Composable () -> Unit) {
    // The controls are placed as on a camera: beyond this, large letters would not fit in them.
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(1.25f))) {
        MaterialTheme(
            colorScheme = darkColorScheme(
                primary = Ink.Accent, onPrimary = Ink.OnAccent, background = Ink.Back, surface = Ink.Panel, onSurface = Ink.Text, onBackground = Ink.Text,
            ),
            content = content,
        )
    }
}

@Composable
fun Words(text: String, modifier: Modifier = Modifier, style: TextStyle = Type.Body, color: Color = Ink.Text, align: TextAlign? = null, lines: Int = Int.MAX_VALUE) =
    Text(text, modifier, color = color, style = style, textAlign = align, maxLines = lines)

@Composable
fun Sign(@DrawableRes icon: Int, modifier: Modifier = Modifier, size: Dp = 22.dp, color: Color = Ink.Text) =
    Icon(painterResource(icon), null, modifier.size(size), color)

/** A round button with a sign, turned so that it can be read however the phone is held. */
@Composable
fun RoundButton(@DrawableRes icon: Int, label: String, modifier: Modifier = Modifier, turn: Float = 0f, on: Boolean = false, onClick: () -> Unit) =
    RoundButton(label, modifier, turn, on, onClick) { Sign(icon, color = it) }

@Composable
fun RoundButton(
    label: String, modifier: Modifier = Modifier, turn: Float = 0f, on: Boolean = false, onClick: () -> Unit, content: @Composable (Color) -> Unit,
) {
    val color by animateColorAsState(if (on) Ink.Accent else Ink.Text, label = "color")
    Box(
        modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClickLabel = label, onClick = onClick)
            .semantics { contentDescription = label },
        Alignment.Center,
    ) {
        Box(Modifier.graphicsLayer { rotationZ = turn }, Alignment.Center) { content(color) }
    }
}

@Composable
fun WideButton(text: String, modifier: Modifier = Modifier, main: Boolean = false, @DrawableRes icon: Int? = null, onClick: () -> Unit) {
    val color = if (main) Ink.OnAccent else Ink.Text
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (main) Ink.Accent else Ink.Button)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 10.dp),
        Arrangement.Center, Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Sign(icon, size = 20.dp, color = color)
            Spacer(Modifier.width(10.dp))
        }
        Words(text, style = Type.Head, color = color, align = TextAlign.Center)
    }
}

/** One of a few. If it is `even` they fill the width, all of the same size. */
@Composable
fun <T> Choice(options: List<Pair<T, String>>, chosen: T?, modifier: Modifier = Modifier, even: Boolean = false, onChoose: (T) -> Unit) {
    Row(modifier.clip(RoundedCornerShape(10.dp)).background(Ink.Well).padding(3.dp)) {
        for ((option, name) in options) {
            val on = option == chosen
            val back by animateColorAsState(if (on) Ink.Accent else Color.Transparent, label = "back")
            Box(
                (if (even) Modifier.weight(1f) else Modifier)
                    .clip(RoundedCornerShape(8.dp))
                    .drawBehind { drawRect(back) }
                    .selectable(on, role = Role.RadioButton) { onChoose(option) }
                    .heightIn(min = 40.dp)
                    .then(if (even) Modifier else Modifier.widthIn(min = 48.dp).padding(horizontal = 12.dp)),
                Alignment.Center,
            ) { Words(name, style = Type.Value, color = if (on) Ink.OnAccent else Ink.Text, lines = 1) }
        }
    }
}

@Composable
fun SwitchRow(text: String, on: Boolean, modifier: Modifier = Modifier, onChange: (Boolean) -> Unit) {
    Row(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .toggleable(on, role = Role.Switch, onValueChange = onChange)
            .heightIn(min = 48.dp),
        Arrangement.SpaceBetween, Alignment.CenterVertically,
    ) {
        Words(text, Modifier.weight(1f).padding(end = 16.dp))
        val at by animateFloatAsState(if (on) 1f else 0f, tween(140), label = "switch")
        Box(
            Modifier.size(42.dp, 24.dp).drawBehind {
                val line = 1.5.dp.toPx()
                val round = CornerRadius(size.height / 2)
                if (at > 0f) drawRoundRect(Ink.Accent.copy(alpha = at), cornerRadius = round)
                if (at < 1f) drawRoundRect(Ink.Faint.copy(alpha = 1 - at), Offset(line / 2, line / 2), Size(size.width - line, size.height - line), round, Stroke(line))
                val r = size.height / 2
                drawCircle(if (on) Ink.OnAccent else Ink.Muted, r - 5.dp.toPx(), Offset(r + (size.width - 2 * r) * at, r))
            },
        )
    }
}

/** How much is done of something, around what is inside. */
@Composable
fun Ring(part: Float, modifier: Modifier = Modifier, color: Color = Ink.Accent, width: Dp = 4.dp, rest: Color = Ink.Line, content: @Composable () -> Unit = {}) {
    val shown by animateFloatAsState(part.coerceIn(0f, 1f), tween(250), label = "ring")
    Box(
        modifier.drawBehind {
            val stroke = Stroke(width.toPx(), cap = StrokeCap.Round)
            val inside = Size(size.width - stroke.width, size.height - stroke.width)
            val corner = Offset(stroke.width / 2, stroke.width / 2)
            drawArc(rest, 0f, 360f, false, corner, inside, style = Stroke(stroke.width))
            if (shown > 0f) drawArc(color, -90f, 360f * shown, false, corner, inside, style = stroke)
        },
        Alignment.Center,
    ) { content() }
}

/** A place that is read upright. */
class Place(
    /** The phone stands up: it is taller than wide. */
    val standing: Boolean,
    /** What the camera of the front takes from each side, as they are read. */
    val cutout: WindowInsets,
)

/**
 * It fills the same place turned by quarters, so that what is inside is read upright however
 * the phone is held. It fades out as it was and comes back turned.
 */
@Composable
fun Upright(quarters: Int, modifier: Modifier = Modifier, content: @Composable BoxScope.(Place) -> Unit) {
    var now by remember { mutableIntStateOf(quarters) }
    val seen = remember { Animatable(1f) }
    LaunchedEffect(quarters) {
        if (now != quarters) {
            seen.animateTo(0f, tween(90))
            now = quarters
        }
        seen.animateTo(1f, tween(170))
    }
    Box(
        modifier.fillMaxSize().layout { measurable, constraints ->
            val (width, height) = constraints.maxWidth to constraints.maxHeight
            val inside = measurable.measure(if (now % 2 == 0) Constraints.fixed(width, height) else Constraints.fixed(height, width))
            layout(width, height) {
                inside.placeWithLayer((width - inside.width) / 2, (height - inside.height) / 2) {
                    rotationZ = now * 90f
                    alpha = seen.value
                }
            }
        },
    ) { content(place(now)) }
}

@Composable
private fun place(quarters: Int): Place {
    val tall = LocalWindowInfo.current.containerSize.run { height > width }
    val density = LocalDensity.current
    val cutout = WindowInsets.displayCutout.run {
        listOf(getLeft(density, LayoutDirection.Ltr), getTop(density), getRight(density, LayoutDirection.Ltr), getBottom(density))
    }
    // What is read at the left of something turned once to the right is at the top of the screen.
    fun side(i: Int) = cutout[(i + quarters) % 4]
    return Place(tall == (quarters % 2 == 0), WindowInsets(side(0), side(1), side(2), side(3)))
}

/** A sheet of the app over the image. */
@Composable
fun Sheet(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(
        modifier
            .clip(RoundedCornerShape(16.dp))
            .background(Ink.Panel.copy(alpha = 0.94f))
            .border(1.dp, Ink.Line, RoundedCornerShape(16.dp))
            .padding(24.dp),
        Arrangement.spacedBy(12.dp),
    ) { content() }
}
