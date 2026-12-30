package app.vrcam.phone.video

import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.view.Choreographer
import android.view.Surface
import app.vrcam.phone.link.FromCompanion
import app.vrcam.phone.space.Look
import app.vrcam.phone.space.Quat
import app.vrcam.phone.space.SensorClock
import app.vrcam.phone.space.V3
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Draws on the screen what the camera of the game sees, or what the one of the
 * phone does.
 *
 * An image of the game is some hundredths of a second old when it gets here,
 * and the phone has gone on turning. Each one says how the phone was turned
 * when it was drawn: here it is drawn where that direction is now, as if the
 * phone were a hole one looks through. Turning does not wait for the network.
 */
class Portal(
    /** How the phone is turned, or will be, at a moment of the clock of the sensors. */
    private val turnAt: (timeNs: Long) -> Quat?,
) : Choreographer.FrameCallback {
    enum class Scene { Nothing, Phone, Game }

    @Volatile var scene = Scene.Nothing

    /** Where the image of the game goes, in pixels of the screen. */
    @Volatile var frame = Rect()

    /** Sharp edges in red, as on the screen of the camera in the game. */
    @Volatile var peaking = false

    /** What the phone knows of the room, over what its camera sees. */
    @Volatile var marks = false

    /** While a photo is read there are no images of the game: the last one stays. */
    @Volatile var held = false

    /** Nanoseconds from an image of the screen to the next. */
    @Volatile var period = 16_666_667L

    /** Quarters of a turn to the right that what is straight along the phone in landscape needs on the screen: see `Grip`. */
    @Volatile var quarters = 0

    /** Where the images of the game have to be decoded to. Without one, there is nowhere to show them. */
    var onSurface: (Surface?) -> Unit = {}

    private class Shown(val time: Long, val turn: Quat?, val selfie: Boolean, val focalMm: Float, val arrived: Long)

    private val showingNow = MutableStateFlow(false)

    /** Images of the game are arriving. */
    val showing = showingNow.asStateFlow()

    /** Milliseconds from the arrival of an image to seeing it. */
    @Volatile var delay = 0f
        private set

    private var thread: HandlerThread? = null
    private var handler: Handler? = null
    private var egl: Egl? = null
    private var width = 0
    private var height = 0

    private lateinit var texture: SurfaceTexture
    private var surface: Surface? = null
    private var arrived = 0
    private val coming = ArrayDeque<Shown>()
    private var shown: Shown? = null
    private var shownAt = 0L

    /** The iris: from 0, closed, to 1. */
    private var open = 0f
    private var drawnAt = 0L
    private val matrix = FloatArray(16)

    private val look = AtomicReference<Look?>()
    private var looked: Look? = null

    private lateinit var game: Program
    private lateinit var phone: Program
    private lateinit var stars: Stars
    private val textures = IntArray(4)

    fun attach(target: Surface, width: Int, height: Int) {
        val thread = HandlerThread("portal", Process.THREAD_PRIORITY_DISPLAY).also { it.start() }
        val handler = Handler(thread.looper)
        this.thread = thread
        this.handler = handler
        handler.post {
            this.width = width
            this.height = height
            open(target)
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    fun resize(width: Int, height: Int) {
        handler?.post {
            this.width = width
            this.height = height
        }
    }

    /** The surface goes away: nothing touches it after this. */
    fun detach() {
        val thread = thread ?: return
        handler?.post {
            Choreographer.getInstance().removeFrameCallback(this)
            close()
            thread.quitSafely()
        }
        thread.join(2000)
        this.thread = null
        handler = null
    }

    /** An image is on its way to the surface with that time, in microseconds. */
    fun expect(timeUs: Long, video: FromCompanion.Video) = synchronized(coming) {
        coming.addLast(Shown(timeUs, video.turn, video.selfie, video.focalMm, System.nanoTime()))
        while (coming.size > 30) coming.removeFirst()
    }

    fun show(look: Look) = this.look.set(look)

    private fun open(target: Surface) {
        egl = Egl(target)
        game = Program(GAME_VERTEX, GAME_FRAGMENT)
        phone = Program(PHONE_VERTEX, PHONE_FRAGMENT)
        stars = Stars()
        GLES20.glGenTextures(4, textures, 0)
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, textures[0])
        smooth(GLES11Ext.GL_TEXTURE_EXTERNAL_OES)
        for (i in 1..3) {
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[i])
            smooth(GLES20.GL_TEXTURE_2D)
        }
        GLES20.glPixelStorei(GLES20.GL_UNPACK_ALIGNMENT, 1)
        texture = SurfaceTexture(textures[0])
        texture.setOnFrameAvailableListener({ arrived++ }, handler)
        surface = Surface(texture).also(onSurface)
        shown = null
        looked = null
        open = 0f
    }

    private fun close() {
        if (egl == null) return
        onSurface(null)
        stars.close()
        surface?.release()
        surface = null
        texture.release()
        egl?.close()
        egl = null
        arrived = 0
    }

    private fun smooth(kind: Int) {
        GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
    }

    override fun doFrame(vsync: Long) {
        val egl = egl ?: return
        Choreographer.getInstance().postFrameCallback(this)
        if (arrived > 0) {
            // Each call takes one: the last one is the one that matters.
            while (arrived > 0) {
                arrived--
                texture.updateTexImage()
            }
            texture.getTransformMatrix(matrix)
            val time = texture.timestamp / 1000
            synchronized(coming) {
                while (coming.isNotEmpty() && coming.first().time <= time) shown = coming.removeFirst()
            }
            shownAt = vsync
            shown?.let { delay += ((vsync + 2 * period - it.arrived) * 1.0e-6f - delay) * 0.05f }
        }
        if (held && vsync - shownAt < STALE) shownAt = vsync
        val showing = scene == Scene.Game && shown != null && vsync - shownAt < STALE
        if (showing != showingNow.value) showingNow.value = showing
        // Without images, the portal closes.
        val passed = ((vsync - drawnAt) * 1.0e-9f).coerceIn(0f, 0.1f)
        drawnAt = vsync
        open = (open + if (showing) passed / OPENING else -passed / CLOSING).coerceIn(0f, 1f)
        GLES20.glViewport(0, 0, width, height)
        GLES20.glClearColor(BACK, BACK, BACK * 1.15f, 1f)
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        when (scene) {
            Scene.Nothing -> {}
            Scene.Phone -> drawPhone(vsync, passed)
            Scene.Game -> drawGame(vsync)
        }
        egl.swap()
    }

    private fun drawGame(vsync: Long) {
        val shown = shown ?: return
        val frame = frame
        if (frame.isEmpty || open == 0f) return
        GLES20.glViewport(frame.left, height - frame.bottom, frame.width(), frame.height())
        // It will be seen a couple of refreshes from now.
        val seen = vsync + period * 5 / 2 + (SensorClock.now() - System.nanoTime())
        // One the phone did not place the camera for is shown straight ahead.
        val since = shown.turn?.let { then -> turnAt(seen)?.let { then.inverse() * it } } ?: Quat.IDENTITY
        game.use()
        GLES20.glUniformMatrix3fv(game["since"], 1, false, columns(since), 0)
        val half = 18f / shown.focalMm.coerceIn(5f, 1000f)
        GLES20.glUniform2f(game["reach"], half, half * 2f / 3f)
        GLES20.glUniform1f(game["side"], if (shown.selfie) -1f else 1f)
        GLES20.glUniformMatrix4fv(game["place"], 1, false, matrix, 0)
        GLES20.glUniform2f(game["turned"], COS[quarters.mod(4)], SIN[quarters.mod(4)])
        // Fast at the start and gently at the end; at the end it is beyond the corners.
        val iris = 1 - (1 - open) * (1 - open) * (1 - open)
        GLES20.glUniform2f(game["iris"], iris * 2.02f, (1 - iris) * 1.4f)
        GLES20.glUniform1f(game["peaking"], if (peaking) 1f else 0f)
        GLES20.glUniform2f(game["pixel"], 1f / 1152f, 1f / 768f)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, textures[0])
        GLES20.glUniform1i(game["image"], 0)
        square(game)
    }

    private fun drawPhone(vsync: Long, passed: Float) {
        look.getAndSet(null)?.let { fresh ->
            looked = fresh
            stars.take(fresh.marks.takeIf { marks }, vsync)
            val (w, h) = fresh.gray.width to fresh.gray.height
            upload(1, w, h, fresh.gray.data)
            upload(2, w / 2, h / 2, fresh.blue)
            upload(3, w / 2, h / 2, fresh.red)
        }
        val looked = looked ?: return
        stars.pass(passed)
        phone.use()
        // Under them it is a little darker and with less color.
        GLES20.glUniform1f(phone["under"], stars.seen)
        listOf("light", "blue", "red").forEachIndexed { i, name ->
            GLES20.glActiveTexture(GLES20.GL_TEXTURE1 + i)
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[1 + i])
            GLES20.glUniform1i(phone[name], 1 + i)
        }
        // It covers the whole screen, and what is left over is cut.
        val turned = (looked.quarters + quarters).mod(4)
        val lying = turned % 2 == 0
        val image = looked.gray.run { if (lying) width.toFloat() / height else height.toFloat() / width }
        val screen = width.toFloat() / height
        val (wide, high) = if (image > screen) screen / image to 1f else 1f to image / screen
        GLES20.glUniform2f(phone["part"], wide, high)
        GLES20.glUniform2f(phone["turned"], COS[turned], SIN[turned])
        square(phone)
        stars.draw(vsync, wide, high, COS[turned], SIN[turned])
    }

    private fun upload(texture: Int, width: Int, height: Int, data: ByteArray) {
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0 + texture)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[texture])
        GLES20.glTexImage2D(
            GLES20.GL_TEXTURE_2D, 0, GLES20.GL_LUMINANCE, width, height, 0, GLES20.GL_LUMINANCE, GLES20.GL_UNSIGNED_BYTE, ByteBuffer.wrap(data),
        )
    }

    private fun square(program: Program) {
        val at = program.attribute("at")
        GLES20.glEnableVertexAttribArray(at)
        GLES20.glVertexAttribPointer(at, 2, GLES20.GL_FLOAT, false, 0, CORNERS)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        GLES20.glDisableVertexAttribArray(at)
    }

    private fun columns(turn: Quat): FloatArray {
        val axes = listOf(V3(1.0, 0.0, 0.0), V3(0.0, 1.0, 0.0), V3(0.0, 0.0, 1.0)).map(turn::rotate)
        return FloatArray(9) { i -> axes[i / 3].run { if (i % 3 == 0) x else if (i % 3 == 1) y else z }.toFloat() }
    }

    private companion object {
        /** Nanoseconds without a new image. */
        const val STALE = 1_500_000_000L
        /** Seconds. */
        const val OPENING = 0.2f
        const val CLOSING = 0.35f
        const val BACK = 0.031f
        val COS = floatArrayOf(1f, 0f, -1f, 0f)
        val SIN = floatArrayOf(0f, 1f, 0f, -1f)
        val CORNERS: java.nio.FloatBuffer = ByteBuffer.allocateDirect(32).order(ByteOrder.nativeOrder()).asFloatBuffer()
            .put(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f)).apply { position(0) }

        /** `ray` is where each point of the screen looks, along the axes of the phone. */
        const val GAME_VERTEX = """
            attribute vec2 at;
            uniform vec2 reach;
            uniform vec2 turned;
            varying vec2 ray;
            varying vec2 spot;
            void main() {
                gl_Position = vec4(at, 0.0, 1.0);
                vec2 along = vec2(at.x * turned.x - at.y * turned.y, at.x * turned.y + at.y * turned.x);
                spot = along * vec2(1.5, 1.0);
                ray = along * reach;
            }
        """

        /**
         * A selfie looks the other way and is shown as a mirror does: a point
         * of the screen is the reflection of what is behind whoever looks.
         */
        const val GAME_FRAGMENT = """
            #extension GL_OES_EGL_image_external : require
            precision highp float;
            uniform samplerExternalOES image;
            uniform mat3 since;
            uniform mat4 place;
            uniform vec2 reach;
            uniform vec2 pixel;
            uniform float side;
            uniform float peaking;
            uniform vec2 iris;
            varying vec2 ray;
            varying vec2 spot;
            // How far a point is from the center, for an opening of seven blades.
            float blades(vec2 at) {
                float slice = 0.8975979;
                float around = mod(atan(at.y, at.x) + iris.y + 10.0 * slice, slice) - 0.5 * slice;
                return length(at) * cos(around);
            }
            float light(vec2 at) {
                return dot(texture2D(image, (place * vec4(at, 0.0, 1.0)).xy).rgb, vec3(0.2126, 0.7152, 0.0722));
            }
            // How much the light changes from one side to the other.
            float edge(vec2 at, vec2 reach) {
                return length(vec2(
                    light(at + vec2(reach.x, 0.0)) - light(at - vec2(reach.x, 0.0)),
                    light(at + vec2(0.0, reach.y)) - light(at - vec2(0.0, reach.y))));
            }
            vec3 blurred(vec2 at, float reach) {
                vec3 sum = vec3(0.0);
                for (int i = 0; i < 12; i++) {
                    float turn = float(i) * 2.399963;
                    vec2 to = vec2(cos(turn), sin(turn)) * sqrt((float(i) + 0.5) / 12.0) * vec2(reach, reach * 1.5);
                    sum += texture2D(image, (place * vec4(clamp(at + to, 0.002, 0.998), 0.0, 1.0)).xy).rgb;
                }
                return sum / 12.0;
            }
            void main() {
                vec3 seen = since * vec3(ray, side);
                float depth = seen.z * side;
                vec2 at = seen.xy / (max(depth, 0.001) * reach);
                // Turning fast, one looks beyond the last image: what is near its edge goes
                // on there, as in a mirror and out of focus, until the next one comes.
                float far = max(abs(at.x), abs(at.y));
                float inside = depth > 0.0 ? 1.0 - 0.6 * smoothstep(1.2, 3.0, far) : 0.4;
                float soft = smoothstep(1.0, 1.15, far);
                at = clamp(1.0 - abs(mod(at + 1.0, 4.0) - 2.0), -0.997, 0.997);
                if (iris.x < 2.0) inside *= 1.0 - smoothstep(iris.x - 0.012, iris.x, blades(spot));
                vec2 uv = vec2(0.5 + 0.5 * at.x * side, 0.5 + 0.5 * at.y);
                vec3 color = texture2D(image, (place * vec4(uv, 0.0, 1.0)).xy).rgb;
                if (soft > 0.0) color = mix(color, blurred(uv, 0.035 * soft), soft);
                if (peaking > 0.5 && far < 1.0) {
                    // Sharp is what changes at once: out of focus it takes several pixels.
                    float close = edge(uv, pixel);
                    float sharp = smoothstep(0.5, 0.75, close / max(edge(uv, 3.0 * pixel), 0.001));
                    color = mix(color, vec3(1.0, 0.16, 0.1), sharp * smoothstep(0.045, 0.11, close));
                }
                gl_FragColor = vec4(mix(vec3(0.031, 0.031, 0.036), color, inside), 1.0);
            }
        """

        const val PHONE_VERTEX = """
            attribute vec2 at;
            uniform vec2 part;
            uniform vec2 turned;
            varying vec2 uv;
            void main() {
                gl_Position = vec4(at, 0.0, 1.0);
                vec2 seen = at * part;
                vec2 image = vec2(seen.x * turned.x - seen.y * turned.y, seen.x * turned.y + seen.y * turned.x);
                uv = vec2(0.5 + 0.5 * image.x, 0.5 - 0.5 * image.y);
            }
        """

        const val PHONE_FRAGMENT = """
            precision mediump float;
            uniform sampler2D light;
            uniform sampler2D blue;
            uniform sampler2D red;
            uniform float under;
            varying vec2 uv;
            void main() {
                float y = texture2D(light, uv).r * (1.0 - 0.4 * under);
                float u = (texture2D(blue, uv).r - 0.5) * (1.0 - 0.6 * under);
                float v = (texture2D(red, uv).r - 0.5) * (1.0 - 0.6 * under);
                gl_FragColor = vec4(y + 1.402 * v, y - 0.344 * u - 0.714 * v, y + 1.772 * u, 1.0);
            }
        """
    }
}
