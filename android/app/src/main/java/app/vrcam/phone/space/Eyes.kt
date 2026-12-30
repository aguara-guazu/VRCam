package app.vrcam.phone.space

/** What keeps the phone from knowing where it is. */
enum class Trouble {
    Dark,
    Fast,

    /** Nothing to hold on to: a white wall. */
    Plain,

    /** Another app has the camera. */
    Camera,

    /** It has just started, or it does not say. */
    Starting,

    /** It has to be still for a moment to begin. */
    Still,

    /** And then move to a side, to know how large things are. */
    Aside,

    /** It knows a room, and does not see it yet. */
    Searching,

    /** The phone cannot tell where it is. */
    Failed,
}

/** What sees where the phone is: the engine of the app, or ARCore. */
interface Eyes {
    /** On the thread of each one. */
    interface Listener {
        /**
         * Where the phone was at a moment, by the clock of the sensors, in the
         * space with that number; and what may make it lose its place, if anything.
         */
        fun onSeen(timeNs: Long, phone: Pose, space: Long, warning: Trouble? = null)

        /** It is not known where it is. */
        fun onTrouble(trouble: Trouble)
        fun onLook(look: Look)

        /** It takes all the light it can, and it has not been enough for a while. */
        fun onShort() = Unit
    }

    /** Whether the images are wanted too. */
    var looks: Boolean

    fun start()

    /** Lets go of the camera. What it knows of the room is kept for when it starts again. */
    fun pause()
    fun close()
}
