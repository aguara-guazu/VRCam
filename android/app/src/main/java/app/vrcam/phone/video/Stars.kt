package app.vrcam.phone.video

import android.content.res.Resources
import android.opengl.GLES20
import android.os.Process
import app.vrcam.phone.space.Cloud
import app.vrcam.phone.space.Marks
import app.vrcam.phone.space.RoomTracker.Learning
import app.vrcam.phone.space.V3
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * What the phone knows of the room, over what its camera sees and where it is in
 * it: the points it finds its place by and, between them, a net of triangles with
 * the color of their distance. What has no net was not scanned yet. A wave goes
 * through the room from the phone, and lights everything up as it gets to it.
 */
internal class Stars : AutoCloseable {
    private val net = Program(NET_VERTEX, NET_FRAGMENT)
    private val dots = Program(DOT_VERTEX, DOT_FRAGMENT)
    private val buffers = IntArray(2).also { GLES20.glGenBuffers(2, it, 0) }
    private val unit = Resources.getSystem().displayMetrics.density
    private val lives = Lives()
    private var marks: Marks? = null

    /** What is in the buffer of the points. */
    private var cloud: Cloud? = null
    private var here = false
    private var begun = 0L
    private var lastAt = 0L

    /** When the room was known. */
    private var knownAt = Float.NaN

    // The net takes longer than what there is from an image of the screen to the next: it is made aside.
    private val aside = Executors.newSingleThreadExecutor { work ->
        Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
            work.run()
        }, "net")
    }
    private var mesh = Mesh()
    private val busy = AtomicBoolean()
    private val made = AtomicReference<Pair<Mesh, FloatArray>?>()
    private var madeAt = 0L
    private var corners = 0

    /** How much is seen of all this, from 0 to 1. */
    var seen = 0f
        private set

    private fun time(ns: Long) = (ns - begun) * 1.0e-9f

    /** What comes with a new image, if it is known where it was taken from. */
    fun take(marks: Marks?, ns: Long) {
        here = marks != null
        if (marks == null) return
        if (cloud == null || ns - lastAt > FORGET) {
            // Whatever comes after so long is seen for the first time.
            lives.clear()
            mesh = Mesh()
            corners = 0
            begun = ns
            cloud = null
            knownAt = Float.NaN
        }
        lastAt = ns
        this.marks = marks
        if (marks.learning != Learning.Known) knownAt = Float.NaN else if (knownAt.isNaN()) knownAt = time(ns)
        weave(marks, ns)
        if (marks.cloud === cloud) return
        cloud = marks.cloud
        lives.take(marks.cloud, time(ns))
        fill(buffers[0], lives.data)
    }

    private fun weave(marks: Marks, ns: Long) {
        if (ns - madeAt < AGAIN || !busy.compareAndSet(false, true)) return
        madeAt = ns
        val (mesh, now) = mesh to time(ns)
        aside.execute {
            try {
                made.set(mesh to mesh.take(marks, now))
            } finally {
                busy.set(false)
            }
        }
    }

    private fun fill(buffer: Int, with: FloatArray) {
        val data = ByteBuffer.allocateDirect(with.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer().put(with).position(0)
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffer)
        GLES20.glBufferData(GLES20.GL_ARRAY_BUFFER, with.size * 4, data, GLES20.GL_DYNAMIC_DRAW)
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, 0)
    }

    /** Seconds since the last image of the screen. */
    fun pass(seconds: Float) {
        seen = (seen + if (here) seconds / 0.5f else -seconds / 0.3f).coerceIn(0f, 1f)
    }

    /** With the part of the image that is on the screen, and how it is turned: as the image itself. */
    fun draw(ns: Long, wide: Float, high: Float, cos: Float, sin: Float) {
        val marks = marks ?: return
        made.getAndSet(null)?.let { (from, data) ->
            if (from !== mesh) return@let
            corners = data.size / Mesh.EACH
            fill(buffers[1], data)
        }
        if (seen == 0f) return
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        val now = time(ns)
        for ((program, count) in listOf(net to corners, dots to lives.size)) {
            if (count == 0) continue
            program.use()
            place(program, marks, wide, high, cos, sin)
            GLES20.glUniform1f(program["now"], now)
            GLES20.glUniform1f(program["seen"], seen)
            // While it thinks the waves go faster; when it is done the last one leaves everything green.
            val every = if (marks.learning == Learning.Finishing) 1.3f else 3.2f
            val part = (now / every) % 1f
            GLES20.glUniform2f(program["wave"], part * FARTHEST, if (knownAt.isNaN()) 1 - part * part else 0f)
            GLES20.glUniform1f(program["known"], if (knownAt.isNaN()) -1f else (now - knownAt) * FARTHEST)
            if (program === net) {
                draw(net, buffers[1], GLES20.GL_TRIANGLES, count, Mesh.EACH, "point" to 3, "middle" to 4, "life" to 3)
            } else {
                GLES20.glUniform1f(dots["unit"], unit)
                draw(dots, buffers[0], GLES20.GL_POINTS, count, Lives.EACH, "point" to 3, "life" to 3)
            }
        }
        GLES20.glDisable(GLES20.GL_BLEND)
    }

    private fun draw(program: Program, buffer: Int, kind: Int, count: Int, each: Int, vararg inside: Pair<String, Int>) {
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffer)
        var from = 0
        for ((name, size) in inside) {
            val at = program.attribute(name)
            GLES20.glEnableVertexAttribArray(at)
            GLES20.glVertexAttribPointer(at, size, GLES20.GL_FLOAT, false, each * 4, from * 4)
            from += size
        }
        GLES20.glDrawArrays(kind, 0, count)
        for ((name, _) in inside) GLES20.glDisableVertexAttribArray(program.attribute(name))
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, 0)
    }

    /** What `PLACE` needs. */
    private fun place(program: Program, marks: Marks, wide: Float, high: Float, cos: Float, sin: Float) {
        val back = marks.camera.turn.inverse()
        val axes = listOf(V3(1.0, 0.0, 0.0), V3(0.0, 1.0, 0.0), V3(0.0, 0.0, 1.0)).map(back::rotate)
        GLES20.glUniformMatrix3fv(program["back"], 1, false, axes.flatMap { listOf(it.x.toFloat(), it.y.toFloat(), it.z.toFloat()) }.toFloatArray(), 0)
        marks.camera.at.run { GLES20.glUniform3f(program["eye"], x.toFloat(), y.toFloat(), z.toFloat()) }
        val lens = marks.cloud.lens
        GLES20.glUniform4fv(program["lens"], 1, lens, 0)
        GLES20.glUniform4fv(program["bend"], 1, lens, 4)
        GLES20.glUniform1f(program["span"], lens[8])
        GLES20.glUniform1fv(program["curve"], Cloud.LENS - 9, lens, 9)
        GLES20.glUniform2f(program["part"], wide, high)
        GLES20.glUniform2f(program["turned"], cos, sin)
    }

    override fun close() {
        aside.shutdown()
    }

    private companion object {
        /** Nanoseconds without knowing where the phone is after which it all begins again. */
        const val FORGET = 5_000_000_000L

        /** How often the net is made again, in nanoseconds. */
        const val AGAIN = 200_000_000L

        /** Meters that a wave gets to. */
        const val FARTHEST = 8f

        /** From the room to the screen: where the lens puts it, as `Camera::project` in the engine. */
        const val PLACE = """
            precision highp float;
            uniform mat3 back;
            uniform vec3 eye;
            uniform vec4 lens;
            uniform vec4 bend;
            uniform float span;
            uniform float curve[17];
            uniform vec2 part;
            uniform vec2 turned;
            uniform float now;
            // `z` is how far it is; `false` if it is behind, or too far to a side.
            bool sees(vec3 p) {
                return p.z > 0.1 && dot(p.xy, p.xy) < span * span * 1.15 * p.z * p.z;
            }
            vec4 put(vec3 p) {
                vec2 at = vec2(p.x, -p.y) / max(p.z, 0.05);
                float r = dot(at, at);
                vec2 bent = at * (1.0 + r * (bend.x + r * bend.y))
                    + vec2(2.0 * bend.z * at.x * at.y + bend.w * (r + 2.0 * at.x * at.x), bend.z * (r + 2.0 * at.y * at.y) + 2.0 * bend.w * at.x * at.y);
                float place = min(length(bent) / span, 1.0) * 16.0;
                int i = int(min(place, 15.0));
                bent *= 1.0 + mix(curve[i], curve[i + 1], place - float(i));
                vec2 image = (bent * lens.xy + lens.zw) * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
                return vec4(vec2(image.x * turned.x + image.y * turned.y, image.y * turned.x - image.x * turned.y) / part, 0.0, 1.0);
            }
        """

        /** From the color of the app, near, to a cold one, far; and green once the room is known. */
        const val TONE = """
            uniform vec2 wave;
            uniform float known;
            uniform float seen;
            vec3 tone(float away) {
                vec3 color = mix(vec3(0.99, 0.68, 0.25), vec3(0.97, 0.40, 0.50), smoothstep(0.5, 1.6, away));
                color = mix(color, vec3(0.52, 0.42, 0.99), smoothstep(1.4, 3.0, away));
                color = mix(color, vec3(0.28, 0.76, 0.99), smoothstep(2.8, 5.0, away));
                return mix(color, vec3(0.30, 0.88, 0.45), smoothstep(0.0, 0.8, known - away));
            }
            float lit(float away) {
                float off = (away - wave.x) / (0.15 + 0.1 * wave.x);
                return wave.y * exp(-off * off);
            }
        """

        const val NET_VERTEX = PLACE + """
            attribute vec3 point;
            attribute vec4 middle;
            attribute vec3 life;
            varying vec3 side;
            varying float away;
            varying float young;
            void main() {
                gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
                side = vec3(0.0);
                away = 0.0;
                young = 0.0;
                vec3 m = back * (middle.xyz - eye);
                float age = now - life.y;
                // All of it or nothing: the three corners say the same.
                if (age < 0.0 || m.z - middle.w < 0.1 || !sees(m)) return;
                // It opens from its middle.
                float left = 1.0 - min(age / 0.5, 1.0);
                vec3 p = mix(back * (point - eye), m, left * left * left);
                gl_Position = put(p);
                side = vec3(life.x < 0.5, abs(life.x - 1.0) < 0.5, life.x > 1.5);
                away = length(p);
                young = 1.0 - smoothstep(0.1, 1.1, age);
            }
        """

        const val NET_FRAGMENT = """#extension GL_OES_standard_derivatives : enable
            precision highp float;
        """ + TONE + """
            varying vec3 side;
            varying float away;
            varying float young;
            void main() {
                vec3 near = side / max(fwidth(side), 0.0001);
                float line = 1.0 - smoothstep(0.4, 1.7, min(min(near.x, near.y), near.z));
                float light = lit(away);
                float full = 0.17 + 0.20 * light + 0.35 * young;
                float much = max(full, line * (0.55 + 0.35 * light + 0.45 * young)) * seen;
                gl_FragColor = vec4(mix(tone(away), vec3(1.0), 0.25 * light + 0.35 * young) * much, much);
            }
        """

        const val DOT_VERTEX = PLACE + TONE + """
            attribute vec3 point;
            attribute vec3 life;
            uniform float unit;
            varying vec4 color;
            varying vec3 shape;
            void main() {
                gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
                gl_PointSize = 1.0;
                color = vec4(0.0);
                shape = vec3(0.0);
                vec3 p = back * (point - eye);
                float age = now - life.x;
                if (age < 0.0 || !sees(p)) return;
                gl_Position = put(p);
                float away = length(p);
                // Only seen, it is small and white; once it is known how far it is, it stays.
                float firm = now - life.y;
                float held = smoothstep(0.0, 0.4, firm);
                float ring = firm > 0.0 && firm < 0.7 ? 1.0 - firm / 0.7 : 0.0;
                float light = lit(away);
                // In the units of the screen of Android, from its center.
                float core = mix(1.1, clamp(3.4 / sqrt(away), 1.5, 4.0), held) * smoothstep(0.0, 0.35, age) * (1.0 + 0.6 * light);
                float around = core + 9.0 * ring;
                float most = max(core * 2.2, ring > 0.0 ? around + 1.5 : 0.0);
                gl_PointSize = 2.0 * most * unit;
                shape = vec3(core / most, around / most, ring);
                color = vec4(mix(vec3(0.95), mix(tone(away), vec3(1.0), 0.45), held), mix(0.55, 1.0, held) * seen);
            }
        """

        const val DOT_FRAGMENT = """
            precision mediump float;
            varying vec4 color;
            varying vec3 shape;
            void main() {
                float d = length(gl_PointCoord - 0.5) * 2.0;
                float core = 1.0 - smoothstep(shape.x * 0.7, shape.x, d);
                // Dark around it, to be seen over something as light as it is.
                float rim = 0.4 * (1.0 - smoothstep(shape.x, shape.x * 1.7, d));
                float ring = 0.5 * shape.z * (1.0 - smoothstep(0.03, 0.12, abs(d - shape.y)));
                float light = max(core, ring);
                gl_FragColor = vec4(color.rgb * light, max(light, rim)) * color.a;
            }
        """
    }
}

/** Since when each point is there, and since when it is known how far it is. */
internal class Lives {
    var size = 0
        private set

    /** Of each one: where it is, when it was first seen, when its distance was known, and a number of its own from 0 to 1. */
    var data = FloatArray(0)
        private set
    private var numbers = IntArray(0)

    fun clear() {
        size = 0
        data = FloatArray(0)
        numbers = IntArray(0)
    }

    fun take(cloud: Cloud, now: Float) {
        val (was, had) = data to numbers
        val next = FloatArray(cloud.size * EACH)
        val names = IntArray(cloud.size)
        var old = 0
        for (i in 0 until cloud.size) {
            val number = cloud.number(i)
            // Both are in order.
            while (old < had.size && had[old] < number) old++
            val from = if (old < had.size && had[old] == number) old * EACH else -1
            val own = ((number * -0x61c88647) ushr 8) / 16777216f
            val at = i * EACH
            names[i] = number
            next[at] = cloud.x(i)
            next[at + 1] = cloud.y(i)
            next[at + 2] = cloud.z(i)
            // Those that come together do not show up at once.
            next[at + 3] = if (from >= 0) was[from + 3] else now + own * 0.5f
            val firm = if (from >= 0) was[from + 4] else NEVER
            // One that was fixed goes on being so.
            next[at + 4] = if (firm != NEVER || !cloud.firm(i)) firm else maxOf(now, next[at + 3]) + own * 0.4f
            next[at + 5] = own
        }
        size = cloud.size
        data = next
        numbers = names
    }

    companion object {
        const val EACH = 6
        const val NEVER = 1.0e9f
    }
}
