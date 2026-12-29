package app.vrcam.phone

/** The messages both ends agree on: `tools/dev/phone-vectors.py` writes them, and the companion checks them too. */
object Vectors {
    private val all: Map<String, ByteArray> = Vectors::class.java.getResource("/wire-vectors.txt")!!.readText().lines()
        .filter { '=' in it && !it.startsWith("#") }
        .associate { line -> line.substringBefore('=').trim() to line.substringAfter('=').trim().unhex() }

    operator fun get(name: String): ByteArray = all.getValue(name)
}

fun String.unhex() = chunked(2).map { it.toInt(16).toByte() }.toByteArray()
fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
