package app.vrcam.phone.video

import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.GLES20
import android.view.Surface

/** What is needed to draw with OpenGL from the thread that makes this. Without a surface, to draw nowhere. */
class Egl(surface: Surface?) : AutoCloseable {
    private val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
    private val context: android.opengl.EGLContext
    private val target: android.opengl.EGLSurface

    init {
        val version = IntArray(2)
        check(EGL14.eglInitialize(display, version, 0, version, 1)) { "no EGL" }
        val wanted = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, if (surface == null) EGL14.EGL_PBUFFER_BIT else EGL14.EGL_WINDOW_BIT,
            EGL14.EGL_NONE,
        )
        val configs = arrayOfNulls<EGLConfig>(1)
        val count = IntArray(1)
        check(EGL14.eglChooseConfig(display, wanted, 0, configs, 0, 1, count, 0) && count[0] > 0) { "no EGL configuration" }
        val none = intArrayOf(EGL14.EGL_NONE)
        context = EGL14.eglCreateContext(
            display, configs[0], EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0,
        )
        target = if (surface == null) {
            EGL14.eglCreatePbufferSurface(display, configs[0], intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
        } else {
            EGL14.eglCreateWindowSurface(display, configs[0], surface, none, 0)
        }
        check(EGL14.eglMakeCurrent(display, target, target, context)) { "no EGL surface" }
    }

    /** Shows what was drawn. `false` if the surface is gone. */
    fun swap() = EGL14.eglSwapBuffers(display, target)

    override fun close() {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        EGL14.eglDestroySurface(display, target)
        EGL14.eglDestroyContext(display, context)
        EGL14.eglReleaseThread()
    }
}

/** A pair of shaders and where their variables are. */
class Program(vertex: String, fragment: String) {
    private val id = GLES20.glCreateProgram()
    private val places = HashMap<String, Int>()

    init {
        for ((kind, source) in listOf(GLES20.GL_VERTEX_SHADER to vertex, GLES20.GL_FRAGMENT_SHADER to fragment)) {
            val shader = GLES20.glCreateShader(kind)
            GLES20.glShaderSource(shader, source)
            GLES20.glCompileShader(shader)
            val done = IntArray(1)
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, done, 0)
            check(done[0] != 0) { GLES20.glGetShaderInfoLog(shader) }
            GLES20.glAttachShader(id, shader)
        }
        GLES20.glLinkProgram(id)
        val done = IntArray(1)
        GLES20.glGetProgramiv(id, GLES20.GL_LINK_STATUS, done, 0)
        check(done[0] != 0) { GLES20.glGetProgramInfoLog(id) }
    }

    fun use() = GLES20.glUseProgram(id)
    fun attribute(name: String) = places.getOrPut(name) { GLES20.glGetAttribLocation(id, name) }
    operator fun get(name: String) = places.getOrPut(name) { GLES20.glGetUniformLocation(id, name) }
}
