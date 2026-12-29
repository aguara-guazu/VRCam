package app.vrcam.phone.link

import java.nio.ByteBuffer
import java.security.GeneralSecurityException
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/*
 * Who the phone talks to, and the encryption of what is said (see "Link" in
 * `docs/phone-link.md`). The key is read once, from the code on the monitor.
 * From then on both ends prove they have it and derive new keys for each
 * connection. The other end is `companion/src/phone/secure.rs`.
 */

private const val VERSION: Byte = 1
private const val MAC_SIZE = 32
private const val TAG_SIZE = 16
private const val NONCE_SIZE = 16
private const val DATAGRAM_HEAD = 2 + 4 + 8

private fun ascii(text: String) = text.toByteArray(Charsets.US_ASCII)

private fun ByteArray.startsWith(text: String) = size >= text.length && text.indices.all { this[it] == text[it].code.toByte() }

/** A companion: which one it is and the key that proves it. */
class Identity(val id: ByteArray, val key: ByteArray) {
    init {
        require(id.size == 8 && key.size == 32)
    }

    internal fun sign(vararg parts: ByteArray): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(key, "HmacSHA256"))
        parts.forEach(mac::update)
        return mac.doFinal()
    }

    /** Compares in constant time. */
    internal fun check(signature: ByteArray, vararg parts: ByteArray) = MessageDigest.isEqual(sign(*parts), signature)

    /** The key is never written anywhere by accident. */
    override fun toString() = "Identity"
}

/** What the code to connect says: who the companion is, its key and where it may be. */
class Pairing(val identity: Identity, val port: Int, val addresses: List<String>) {
    override fun toString() = "Pairing"

    companion object {
        fun parse(text: String): Pairing? {
            val fields = fields(text, "vrcam://pair?") ?: return null
            if (fields["v"] != "1") return null
            val id = decode(fields["i"], 8) ?: return null
            val key = decode(fields["k"], 32) ?: return null
            val port = fields["p"]?.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
            val addresses = fields["a"].orEmpty().split(',').filter(::isAddress).take(8)
            return Pairing(Identity(id, key), port, addresses)
        }

        /** Which companion a mark on a monitor belongs to. It has no secrets. */
        fun parseMark(text: String): ByteArray? = fields(text, "vrcam://mark?")?.let { decode(it["i"], 8) }

        private fun fields(text: String, start: String): Map<String, String>? {
            if (!text.startsWith(start) || text.length > 512) return null
            return text.substring(start.length).split('&').associate { it.substringBefore('=') to it.substringAfter('=', "") }
        }

        private fun decode(text: String?, size: Int): ByteArray? = try {
            Base64.getUrlDecoder().decode(text.orEmpty()).takeIf { it.size == size }
        } catch (_: IllegalArgumentException) {
            null
        }

        /** Only numbers: a name would be asked to whoever answers for the network. */
        private fun isAddress(text: String): Boolean {
            val parts = text.split('.')
            return parts.size == 4 && parts.all { p -> p.length in 1..3 && p.all { it in '0'..'9' } && p.toInt() <= 255 }
        }
    }
}

/** One direction of the connection: each message with a counter of its own. */
class Lane(key: ByteArray) {
    private val key = SecretKeySpec(key, "AES")
    private val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    private var next = 0L

    private fun ready(mode: Int, counter: Long, extra: ByteArray, extraSize: Int) {
        val nonce = ByteBuffer.allocate(12).putInt(0).putLong(counter).array()
        cipher.init(mode, key, GCMParameterSpec(8 * TAG_SIZE, nonce))
        cipher.updateAAD(extra, 0, extraSize)
    }

    /** `length | ciphertext | tag`, for TCP. */
    @Synchronized
    fun seal(message: ByteArray): ByteArray {
        val out = ByteArray(4 + message.size + TAG_SIZE)
        val size = message.size + TAG_SIZE
        for (i in 0..3) out[i] = (size shr (8 * i)).toByte()
        ready(Cipher.ENCRYPT_MODE, next++, out, 4)
        cipher.doFinal(message, 0, message.size, out, 4)
        return out
    }

    /** Opens what came after a length. Nothing if it is not what the other end sent. */
    @Synchronized
    fun open(length: ByteArray, sealed: ByteArray): ByteArray? = openAt(next++, length, 4, sealed, 0)

    private fun openAt(counter: Long, extra: ByteArray, extraSize: Int, sealed: ByteArray, from: Int): ByteArray? = try {
        ready(Cipher.DECRYPT_MODE, counter, extra, extraSize)
        cipher.doFinal(sealed, from, sealed.size - from)
    } catch (_: GeneralSecurityException) {
        null
    }

    /** `"VP" | session | counter | ciphertext | tag`, for UDP. */
    @Synchronized
    fun sealDatagram(session: ByteArray, message: ByteArray): ByteArray {
        val out = ByteArray(DATAGRAM_HEAD + message.size + TAG_SIZE)
        ByteBuffer.wrap(out).put(ascii("VP")).put(session).putLong(next)
        ready(Cipher.ENCRYPT_MODE, next++, out, DATAGRAM_HEAD)
        cipher.doFinal(message, 0, message.size, out, DATAGRAM_HEAD)
        return out
    }

    /** The ones that arrive late, after a newer one, or twice, are dropped. */
    @Synchronized
    fun openDatagram(session: ByteArray, datagram: ByteArray): ByteArray? {
        if (datagram.size < DATAGRAM_HEAD + TAG_SIZE || !datagram.startsWith("VP")) return null
        if (!datagram.copyOfRange(2, 6).contentEquals(session)) return null
        val counter = ByteBuffer.wrap(datagram, 6, 8).getLong()
        if (counter < next || counter == Long.MAX_VALUE) return null
        val message = openAt(counter, datagram, DATAGRAM_HEAD, datagram, DATAGRAM_HEAD) ?: return null
        next = counter + 1
        return message
    }
}

/** The four directions of a connection, and what the phone answers to prove it has the key. */
class Keys(bytes: ByteArray, val session: ByteArray, val proof: ByteArray) {
    val fromPhone = Lane(bytes.copyOfRange(0, 32))
    val toPhone = Lane(bytes.copyOfRange(32, 64))
    val datagramsFromPhone = Lane(bytes.copyOfRange(64, 96))
    val datagramsToPhone = Lane(bytes.copyOfRange(96, 128))
}

/** The start of a connection, from the side of the phone. */
class Handshake(private val identity: Identity, private val nonce: ByteArray = random(NONCE_SIZE)) {
    val hello: ByteArray = ascii("VRCP") + VERSION + identity.id + nonce

    /** Checks that the companion has the key too. Nothing if it does not. */
    fun finish(reply: ByteArray): Keys? {
        if (reply.size != REPLY_SIZE || !reply.startsWith("VRCP") || reply[4] != VERSION) return null
        val open = reply.copyOf(reply.size - MAC_SIZE)
        val said = hello + open
        if (!identity.check(reply.copyOfRange(open.size, reply.size), ascii("pc"), said)) return null
        val nonces = nonce + open.copyOfRange(9, 9 + NONCE_SIZE)
        return Keys(expand(identity.key, nonces), open.copyOfRange(5, 9), identity.sign(ascii("phone"), said))
    }

    companion object {
        const val REPLY_SIZE = 4 + 1 + 4 + NONCE_SIZE + MAC_SIZE

        /** HKDF-SHA256, 128 bytes. */
        private fun expand(key: ByteArray, salt: ByteArray): ByteArray {
            fun mac(key: ByteArray, data: ByteArray): ByteArray {
                val mac = Mac.getInstance("HmacSHA256")
                mac.init(SecretKeySpec(key, "HmacSHA256"))
                return mac.doFinal(data)
            }
            val root = mac(salt, key)
            var out = ByteArray(0)
            var last = ByteArray(0)
            for (i in 1..4) {
                last = mac(root, last + ascii("vrcam phone 1") + i.toByte())
                out += last
            }
            return out
        }
    }
}

/** Asking a companion where it is, over UDP. */
class Search(private val identity: Identity, private val nonce: ByteArray = random(NONCE_SIZE)) {
    val question: ByteArray = ascii("VRCQ") + VERSION + identity.id + nonce

    /** The port it listens on, if the answer is really from it. */
    fun port(answer: ByteArray): Int? {
        if (answer.size != 4 + 1 + 2 + MAC_SIZE || !answer.startsWith("VRCA") || answer[4] != VERSION) return null
        val port = answer.copyOfRange(5, 7)
        if (!identity.check(answer.copyOfRange(7, answer.size), ascii("answer"), nonce, port)) return null
        return (port[0].toInt() and 0xFF) or ((port[1].toInt() and 0xFF) shl 8)
    }
}

private fun random(size: Int) = ByteArray(size).also(SecureRandom()::nextBytes)
