package app.vrcam.phone.video

/** What has to be known of the video before decoding it. */
object H264 {
    private const val SPS = 7
    private const val PPS = 8
    private const val WHOLE = 5
    private const val PART = 1

    /** The two parts a decoder needs to start (SPS and PPS), each with its start code. */
    fun header(data: ByteArray): List<ByteArray>? {
        val found = HashMap<Int, ByteArray>()
        var start = afterCode(data, 0)
        while (start != null && start < data.size) {
            val kind = data[start].toInt() and 0x1F
            // The images come after them, and are long.
            if (kind == WHOLE || kind == PART) break
            val next = afterCode(data, start)
            if (kind == SPS || kind == PPS) {
                var end = if (next == null) data.size else next - 3
                while (end > start && data[end - 1] == 0.toByte()) end--
                found[kind] = byteArrayOf(0, 0, 0, 1) + data.copyOfRange(start, end)
            }
            start = next
        }
        return listOf(found[SPS] ?: return null, found[PPS] ?: return null)
    }

    /** Where the next part starts, after its start code (00 00 01). */
    private fun afterCode(data: ByteArray, from: Int): Int? {
        for (i in from..data.size - 3) {
            if (data[i + 2] == 1.toByte() && data[i + 1] == 0.toByte() && data[i] == 0.toByte()) return i + 3
        }
        return null
    }
}
