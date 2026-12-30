package app.vrcam.phone.space

/** The points of the room that the engine holds on to, as it last told them. */
class Cloud(
    /** Four of each one, in the order of their numbers: see `cloud` in `slam/src/jni.rs`. */
    private val data: IntArray,
    /** How the camera sees, to draw over its images: see `sketch` in `slam/src/camera.rs`. */
    val lens: FloatArray,
) {
    val size get() = data.size / 4

    /** Its number: it is the same one while the map is. */
    fun number(i: Int) = data[4 * i] and Int.MAX_VALUE

    /** It is well known how far it is: the phone finds its place by it. */
    fun firm(i: Int) = data[4 * i] < 0

    // Two axes change places, as in all that the engine says: see `Slam.place`.
    fun x(i: Int) = Float.fromBits(data[4 * i + 1])
    fun y(i: Int) = Float.fromBits(data[4 * i + 3])
    fun z(i: Int) = Float.fromBits(data[4 * i + 2])

    companion object {
        const val LENS = 26
    }
}

/** What to draw over an image: the points, and the camera that took it. */
class Marks(val cloud: Cloud, val camera: Pose, val learning: RoomTracker.Learning)
