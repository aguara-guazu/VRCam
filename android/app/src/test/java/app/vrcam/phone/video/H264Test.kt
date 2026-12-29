package app.vrcam.phone.video

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Test

class H264Test {
    private fun bytes(vararg v: Int) = ByteArray(v.size) { v[it].toByte() }
    private val sps = bytes(0x67, 0x42, 0xC0, 0x1F, 0x00, 0x03)
    private val pps = bytes(0x68, 0xCE, 0x3C, 0x80)
    private val image = bytes(0x65, 0x88, 0x84, 0, 0, 1, 0x67, 9)
    private val short = bytes(0, 0, 1)
    private val long = bytes(0, 0, 0, 1)

    @Test
    fun `the two parts are found however they are separated`() {
        val other = bytes(0x09, 0x10)
        for (data in listOf(long + sps + long + pps + long + image, short + other + short + sps + short + pps + short + image, long + pps + short + sps)) {
            val (first, second) = H264.header(data)!!
            assertArrayEquals(long + sps, first)
            assertArrayEquals(long + pps, second)
        }
    }

    @Test
    fun `without one of them there is nothing to begin with`() {
        assertNull(H264.header(long + sps + long + image))
        assertNull(H264.header(long + image + long + pps))
        assertNull(H264.header(ByteArray(0)))
    }
}
