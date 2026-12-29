package app.vrcam.phone.link

import org.json.JSONObject
import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import java.net.SocketException
import java.net.SocketTimeoutException
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

enum class LinkState {
    Searching,
    Connected,

    /** The computer is there and does not want this phone: it has another key now. */
    Refused,
}

/**
 * The connection with a companion: finds it, keeps it and finds it again. Its
 * threads call the listener.
 */
class Link(
    private val identity: Identity,
    private val port: Int,
    addresses: List<String>,
    /** Nanoseconds, of the clock the poses carry. */
    private val clock: () -> Long,
    private val listener: Listener,
    private val broadcasts: () -> List<InetAddress> = ::broadcastAddresses,
) {
    interface Listener {
        fun onState(state: LinkState)
        fun onEvent(event: JSONObject)
        fun onVideo(video: FromCompanion.Video)
        fun onFile(number: Int, data: ByteArray)

        /** Where the companion answered, to look there first the next time. */
        fun onFound(address: String)
    }

    @Volatile private var closed = false
    @Volatile private var current: Connection? = null
    private var known = addresses
    private val worker = thread(name = "link", start = false) { run() }

    fun start() = worker.start()

    /** Says goodbye and stops. It does not wait. */
    fun close() {
        closed = true
        current?.leave()
        worker.interrupt()
    }

    /** Shortest round trip of late, in milliseconds. */
    val trip: Double? get() = current?.sync?.trip?.let { it * 1.0e-6 }

    /** Something the companion has to do. Lost if there is no connection. */
    fun tell(command: JSONObject) {
        current?.post(Wire.text(command.toString()))
    }

    fun tell(what: String, vararg fields: Pair<String, Any>) {
        val command = JSONObject().put("do", what)
        fields.forEach { (name, value) -> command.put(name, value) }
        tell(command)
    }

    fun code(seen: CodeSeen) {
        current?.post(Wire.code(seen))
    }

    /** The one that matters is the last one: it goes by the fastest way. */
    fun pose(message: ByteArray) {
        current?.hurry(message)
    }

    /** What there is of the video here: the companion does not send more than what can be shown. */
    fun seen(arrived: Int, shown: Int) {
        current?.hurry(Wire.seen(arrived, shown))
    }

    private fun run() {
        while (!closed) {
            listener.onState(LinkState.Searching)
            try {
                val connection = connect()
                if (connection != null) {
                    current = connection
                    if (closed) connection.leave()
                    connection.run()
                    current = null
                }
                // Not at once: a computer that is off does not turn on faster.
                Thread.sleep(if (connection != null) 200 else 800)
            } catch (_: InterruptedException) {
                // Closed: the condition of the loop says so.
            }
        }
    }

    private fun connect(): Connection? {
        val places = listOfNotNull(ask()) + known.map { InetSocketAddress(InetAddress.getByName(it), port) }
        for (place in places.distinct()) {
            if (closed) return null
            val socket = Socket()
            try {
                socket.tcpNoDelay = true
                socket.connect(place, 1500)
                socket.soTimeout = 4000
                val handshake = Handshake(identity)
                socket.getOutputStream().write(handshake.hello)
                val reply = ByteArray(Handshake.REPLY_SIZE)
                DataInputStream(socket.getInputStream()).readFully(reply)
                val keys = handshake.finish(reply)
                if (keys != null) {
                    socket.getOutputStream().write(keys.proof)
                    val address = place.address.hostAddress.orEmpty()
                    known = listOf(address) + (known - address)
                    listener.onFound(address)
                    return Connection(socket, keys)
                }
            } catch (_: EOFException) {
                listener.onState(LinkState.Refused)
            } catch (_: IOException) {
                // Nobody there: the next one.
            }
            socket.close()
        }
        return null
    }

    /** Asks where the companion is, at the places it was and to the whole network. */
    private fun ask(): InetSocketAddress? {
        val search = Search(identity)
        try {
            DatagramSocket().use { socket ->
                socket.broadcast = true
                socket.soTimeout = 300
                val buffer = DatagramPacket(ByteArray(128), 128)
                repeat(3) {
                    if (closed) return null
                    for (to in known.map(InetAddress::getByName) + broadcasts()) {
                        try {
                            socket.send(DatagramPacket(search.question, search.question.size, to, port))
                        } catch (_: IOException) {
                            // No way there from here.
                        }
                    }
                    try {
                        while (true) {
                            buffer.length = buffer.data.size
                            socket.receive(buffer)
                            val found = search.port(buffer.data.copyOf(buffer.length)) ?: continue
                            return InetSocketAddress(buffer.address, found)
                        }
                    } catch (_: SocketTimeoutException) {
                        // Once more.
                    }
                }
            }
        } catch (_: IOException) {
            // Without a network there is nobody to ask.
        }
        return null
    }

    private inner class Connection(private val socket: Socket, private val keys: Keys) {
        val sync = ClockSync()
        private val outbox = LinkedBlockingQueue<ByteArray>()
        private val datagrams = DatagramSocket().apply { connect(socket.inetAddress, socket.port) }
        private val files = HashMap<Int, ByteArray>()
        private var number = 0

        /** Last time an answer came over UDP: without them, everything goes over TCP. */
        @Volatile private var fastAt = 0L
        @Volatile private var open = true

        fun post(message: ByteArray) {
            if (open) outbox.add(message)
        }

        fun hurry(message: ByteArray) {
            if (System.nanoTime() - fastAt < FAST_FOR && fastAt != 0L) {
                try {
                    val sealed = keys.datagramsFromPhone.sealDatagram(keys.session, message)
                    datagrams.send(DatagramPacket(sealed, sealed.size))
                } catch (_: IOException) {
                    // The next one is a few milliseconds away.
                }
            } else if (outbox.size < 2) {
                outbox.add(message)
            }
        }

        fun leave() {
            outbox.add(Wire.text("""{"do":"bye"}"""))
            outbox.add(END)
        }

        fun run() {
            socket.soTimeout = SILENCE
            val writer = thread(name = "link-out") { write() }
            val listening = thread(name = "link-fast") { listen() }
            listener.onState(LinkState.Connected)
            try {
                read()
            } catch (_: IOException) {
                // Cut: it is looked for again.
            }
            open = false
            outbox.add(END)
            shut()
            writer.join()
            listening.join()
        }

        private fun shut() {
            try {
                socket.close()
            } catch (_: IOException) {
                // It was closed.
            }
            datagrams.close()
        }

        private fun read() {
            val from = DataInputStream(socket.getInputStream().buffered(64 * 1024))
            val length = ByteArray(4)
            while (true) {
                from.readFully(length)
                val size = length.foldRight(0) { b, all -> (all shl 8) or (b.toInt() and 0xFF) }
                if (size !in 0..LARGEST) return
                val sealed = ByteArray(size)
                from.readFully(sealed)
                val got = clock()
                // Something changed on the way: nothing after it can be trusted.
                val message = keys.toPhone.open(length, sealed) ?: return
                receive(message, got)
            }
        }

        private fun listen() {
            val packet = DatagramPacket(ByteArray(2048), 2048)
            while (open) {
                try {
                    packet.length = packet.data.size
                    datagrams.receive(packet)
                } catch (_: SocketException) {
                    // Closed, or nobody listens there yet.
                    if (datagrams.isClosed) return
                    Thread.sleep(50)
                    continue
                } catch (_: IOException) {
                    continue
                }
                val got = clock()
                val message = keys.datagramsToPhone.openDatagram(keys.session, packet.data.copyOf(packet.length)) ?: continue
                fastAt = System.nanoTime()
                receive(message, got)
            }
        }

        private fun receive(message: ByteArray, got: Long) {
            when (val said = Wire.decode(message)) {
                is FromCompanion.Pong -> {
                    val offset = synchronized(sync) { sync.pong(said.sent, said.arrived, said.answered, got) }
                    if (offset != null) post(Wire.text("""{"do":"clock","offset":$offset}"""))
                }
                is FromCompanion.Event -> try {
                    listener.onEvent(JSONObject(said.json))
                } catch (_: org.json.JSONException) {
                    // Not understood: the rest still serves.
                }
                is FromCompanion.Video -> listener.onVideo(said)
                is FromCompanion.File -> piece(said)
                null -> {}
            }
        }

        /** Files come in order, in pieces, between everything else. */
        private fun piece(piece: FromCompanion.File) {
            if (piece.total !in 1..LARGEST_FILE || piece.offset !in 0..piece.total - piece.data.size) return
            if (piece.offset == 0) files[piece.number] = ByteArray(piece.total)
            val whole = files[piece.number]?.takeIf { it.size == piece.total } ?: return
            piece.data.copyInto(whole, piece.offset)
            if (piece.offset + piece.data.size == whole.size) {
                files.remove(piece.number)
                listener.onFile(piece.number, whole)
            }
        }

        private fun write() {
            val start = System.nanoTime()
            var fastPing = start
            var slowPing = start
            try {
                val out = socket.getOutputStream()
                while (true) {
                    val now = System.nanoTime()
                    if (now >= fastPing) {
                        // Often at the start, to know the clock of the other end soon.
                        fastPing = now + if (now - start < 3 * SECOND) SECOND / 12 else SECOND / 3
                        val ping = keys.datagramsFromPhone.sealDatagram(keys.session, Wire.ping(number++, clock()))
                        try {
                            datagrams.send(DatagramPacket(ping, ping.size))
                        } catch (_: IOException) {
                            // There is TCP too.
                        }
                    }
                    if (now >= slowPing) {
                        // It is also how the companion knows that the phone is still there.
                        slowPing = now + SECOND
                        out.write(keys.fromPhone.seal(Wire.ping(number++, clock())))
                    }
                    val wait = (minOf(fastPing, slowPing) - System.nanoTime()).coerceAtLeast(0)
                    val message = outbox.poll(wait, TimeUnit.NANOSECONDS) ?: continue
                    if (message === END) break
                    out.write(keys.fromPhone.seal(message))
                }
            } catch (_: IOException) {
                // The one that reads notices too.
            }
            shut()
        }
    }

    private companion object {
        const val SECOND = 1_000_000_000L
        const val FAST_FOR = 2 * SECOND
        /** The companion answers something every second. */
        const val SILENCE = 5000
        const val LARGEST = 8 * 1024 * 1024
        const val LARGEST_FILE = 96 * 1024 * 1024
        val END = ByteArray(0)
    }
}

/** Where to ask "is it here?" in every network the phone is in. */
fun broadcastAddresses(): List<InetAddress> = try {
    NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
        .filter { it.isUp && !it.isLoopback }
        .flatMap { it.interfaceAddresses }
        .mapNotNull { it.broadcast }
} catch (_: SocketException) {
    emptyList()
}
