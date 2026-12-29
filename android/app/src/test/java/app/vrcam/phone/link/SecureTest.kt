package app.vrcam.phone.link

import app.vrcam.phone.Vectors
import app.vrcam.phone.hex
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class SecureTest {
    // Not a secret: the one of the shared test vectors.
    private val identity = Identity(ByteArray(8) { (it + 1).toByte() }, ByteArray(32) { it.toByte() })
    private val nonce = ByteArray(16) { 0x11 }

    private fun keys() = Handshake(identity, nonce).finish(Vectors["reply"])!!

    @Test
    fun `both ends agree`() {
        val handshake = Handshake(identity, nonce)
        assertEquals(Vectors["hello"].hex(), handshake.hello.hex())
        val keys = handshake.finish(Vectors["reply"])!!
        assertEquals(Vectors["proof"].hex(), keys.proof.hex())
        assertEquals(Vectors["sealed_one"].hex(), keys.fromPhone.seal("one".toByteArray()).hex())
        assertEquals(Vectors["sealed_two"].hex(), keys.fromPhone.seal("two".toByteArray()).hex())
        assertEquals(Vectors["datagram"].hex(), keys.datagramsFromPhone.sealDatagram(keys.session, "pose".toByteArray()).hex())
        for ((name, text) in listOf("sealed_one_back" to "one", "sealed_two_back" to "two")) {
            val sealed = Vectors[name]
            assertArrayEquals(text.toByteArray(), keys.toPhone.open(sealed.copyOf(4), sealed.copyOfRange(4, sealed.size)))
        }
        assertArrayEquals("pong".toByteArray(), keys.datagramsToPhone.openDatagram(keys.session, Vectors["datagram_back"]))
        val search = Search(identity, nonce)
        assertEquals(Vectors["question"].hex(), search.question.hex())
        assertEquals(29570, search.port(Vectors["answer"]))
    }

    @Test
    fun `strangers and repeated messages are rejected`() {
        val changed = Vectors["reply"].copyOf().also { it[30] = (it[30] + 1).toByte() }
        assertNull(Handshake(identity, nonce).finish(changed))
        assertNull(Handshake(identity, ByteArray(16)).finish(Vectors["reply"]))
        assertNull(Handshake(Identity(identity.id, ByteArray(32)), nonce).finish(Vectors["reply"]))
        assertNull(Handshake(identity, nonce).finish(Vectors["reply"].copyOf(20)))
        assertNull(Search(identity, ByteArray(16)).port(Vectors["answer"]))

        val keys = keys()
        val datagram = Vectors["datagram_back"]
        assertNull(keys.datagramsToPhone.openDatagram(ByteArray(4), datagram))
        assertNull(keys.datagramsToPhone.openDatagram(keys.session, datagram.copyOf(datagram.size - 1)))
        assertNotNull(keys.datagramsToPhone.openDatagram(keys.session, datagram))
        assertNull(keys.datagramsToPhone.openDatagram(keys.session, datagram))
        val sealed = Vectors["sealed_two_back"]
        // The second one in the place of the first.
        assertNull(keys().toPhone.open(sealed.copyOf(4), sealed.copyOfRange(4, sealed.size)))
    }

    @Test
    fun `the code on the monitor is read`() {
        val text = "vrcam://pair?v=1&i=BwcHBwcHBwc&k=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8&p=29570&a=192.168.1.20,10.0.0.5"
        val pairing = Pairing.parse(text)!!
        assertEquals("0707070707070707", pairing.identity.id.hex())
        assertEquals(identity.key.hex(), pairing.identity.key.hex())
        assertEquals(29570 to listOf("192.168.1.20", "10.0.0.5"), pairing.port to pairing.addresses)
        // Nothing of it is written by accident.
        assertEquals("Pairing Identity", "$pairing ${pairing.identity}")
        assertEquals(listOf("10.0.0.5"), Pairing.parse(text.replace("192.168.1.20", "somewhere.example"))!!.addresses)
        for (bad in listOf("", "https://example.com", text.replace("v=1", "v=2"), text.replace("29570", "0"), text.replace("&k=AA", "&k="), text.replace("i=Bw", "i=*w"))) {
            assertNull(bad, Pairing.parse(bad))
        }
        assertEquals("0707070707070707", Pairing.parseMark("vrcam://mark?i=BwcHBwcHBwc")!!.hex())
        assertNull(Pairing.parseMark(text))
    }

    @Test
    fun `clock of the computer is found among slow answers`() {
        val sync = ClockSync()
        val truth = 987_654_321_000L
        val dice = java.util.Random(3)
        var last = 0L
        for (i in 0 until 60) {
            val sent = i * 50_000_000L
            // One way takes longer than the other, at times much longer.
            val there = 1_000_000L + (dice.nextDouble() * dice.nextDouble() * 20e6).toLong()
            val back = 1_000_000L + (dice.nextDouble() * dice.nextDouble() * 30e6).toLong()
            val arrived = sent + there + truth
            sync.pong(sent, arrived, arrived + 200_000, sent + there + 200_000 + back)?.let { last = it }
        }
        assertEquals(truth.toDouble(), last.toDouble(), 1.0e6)
        // An impossible answer changes nothing.
        assertNull(sync.pong(10, 5, 4, 3))
    }
}
