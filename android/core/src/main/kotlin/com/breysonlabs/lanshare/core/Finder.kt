package com.breysonlabs.lanshare.core

import java.io.Closeable
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import kotlin.concurrent.thread

/** A computer that runs LAN Share. */
data class Computer(val name: String, val url: String) {
    val address get() = url.removePrefix("http://")
}

/** Computers running LAN Share say so on the network every five seconds (src/discover.rs). This listens. */
class Finder(private val changed: (List<Computer>) -> Unit) : Closeable {
    private val socket = DatagramSocket(null).apply {
        reuseAddress = true
        bind(InetSocketAddress(PORT))
        soTimeout = 2000 // look up now and then, to notice who has gone
    }
    private val seen = LinkedHashMap<String, Pair<Computer, Long>>()

    init {
        thread(name = "finder", isDaemon = true) {
            val packet = DatagramPacket(ByteArray(1024), 1024)
            var told = emptyList<Computer>()
            while (!socket.isClosed) {
                packet.length = 1024
                val heard = try {
                    socket.receive(packet)
                    readHello(String(packet.data, 0, packet.length), packet.address)
                } catch (_: IOException) { // nobody spoke, or it was closed
                    null
                }
                val now = System.nanoTime()
                if (heard != null) seen[heard.url] = heard to now
                seen.values.removeAll { (_, at) -> now - at > 20_000_000_000 }
                val list = seen.values.map { it.first }.sortedBy { it.name.lowercase() }
                if (list != told && !socket.isClosed) { told = list; changed(list) }
            }
        }
    }

    override fun close() = socket.close()

    companion object {
        const val PORT = 45454

        /** Only an address on the machine that sent it counts, so nobody can lead the app somewhere else. */
        fun readHello(text: String, from: InetAddress): Computer? {
            val m = Json.read(text) ?: return null
            val url = m["url"] as? String ?: return null
            val port = url.substringAfter("http://${from.hostAddress}:", "").toIntOrNull()
            if (m["lanshare"] != 1L || port !in 1..65535) return null
            return Computer((m["name"] as? String)?.take(60)?.ifBlank { null } ?: "LAN Share", "http://${from.hostAddress}:$port")
        }

        /** An address on the home network, which is the only kind that a QR code or another device may send this phone to. */
        fun isHome(url: String): Boolean {
            val m = Regex("""http://(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):(\d{1,5})""").matchEntire(url) ?: return false
            val (a, b, c, d, port) = m.destructured.toList().map(String::toInt)
            return maxOf(a, b, c, d) < 256 && port in 1..65535 && (a == 10 || a == 192 && b == 168 || a == 172 && b in 16..31 || a == 169 && b == 254)
        }

        /** What someone typed, as an address: "192.168.0.103" or "192.168.0.103:8080" or a whole web address. */
        fun readAddress(typed: String): String? {
            val t = typed.trim().removePrefix("http://").trimEnd('/')
            val m = Regex("""([\w.-]+?)(?::(\d{1,5}))?""").matchEntire(t) ?: return null
            val port = m.groupValues[2].ifEmpty { "8080" }.toInt()
            return if (port in 1..65535) "http://${m.groupValues[1]}:$port" else null
        }
    }
}
