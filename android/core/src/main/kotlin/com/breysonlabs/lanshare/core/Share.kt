package com.breysonlabs.lanshare.core

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import okhttp3.Call
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.BufferedSink

/** A file on the phone. */
interface Source {
    val size: Long
    val type: String

    /** The file from byte `from` on. Throws only an IOException. */
    fun open(from: Long): InputStream
}

/** Someone is using a file. A player asks for it in pieces, which count as one. */
class Use internal constructor(val by: String, val path: String, val size: Long, val plays: Boolean) {
    private val open = AtomicInteger()
    private val total = AtomicLong()
    @Volatile private var at = 0L
    @Volatile private var last = System.nanoTime()

    /** Bytes sent so far, for the speed. */
    val sent get() = total.get()

    /** How far into the file, from 0 to 1. */
    val progress get() = if (size == 0L) 1f else (at.toFloat() / size).coerceIn(0f, 1f)

    /** A player that has enough for now comes back soon, so wait a little before it counts as gone. */
    val going get() = open.get() > 0 || System.nanoTime() - last < (if (plays) 15_000_000_000 else 1_500_000_000)

    internal fun begin(from: Long) { open.incrementAndGet(); at = from }
    internal fun moved(n: Int, to: Long) { total.addAndGet(n.toLong()); at = to; last = System.nanoTime() }
    internal fun end() { open.decrementAndGet(); last = System.nanoTime() }
}

/**
 * Something this phone shares, for as long as it's open. The files stay here: the computer is only told their names and sizes
 * over a WebSocket, asks on it for the file or the part that someone wants, and gets that in a request of its own.
 * `next` is where the files will be if the computer goes away; open pages go there by themselves.
 */
class Share(private val server: Server, phone: String, val title: String, val files: Map<String, Source>, next: String?, private val changed: () -> Unit) : Closeable {
    private val address = "${server.url}/ws".toHttpUrl().newBuilder().addQueryParameter("parts", "1").addQueryParameter("name", "$phone · $title")
        .apply { if (next != null) addQueryParameter("next", next) }.build()
    private val timer: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { Thread(it, "share").apply { isDaemon = true } }
    private val senders = Executors.newCachedThreadPool { Thread(it, "send").apply { isDaemon = true } }
    private val calls = ConcurrentHashMap.newKeySet<Call>()
    private val using = ConcurrentHashMap<Pair<String, String>, Use>()
    private var socket: WebSocket? = null // only used on the timer's thread

    /** Is the computer there right now? */
    @Volatile var connected = false
        private set

    val size = files.values.sumOf { it.size }

    /** Who is using which file right now. */
    fun uses(): List<Use> {
        using.values.removeAll { !it.going }
        return using.values.sortedWith(compareBy({ it.by }, { it.path }))
    }

    init {
        timer.execute(::connect)
    }

    private fun connect() {
        socket = server.patient.newWebSocket(Request.Builder().url(address).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                webSocket.send(Json.write(files.mapValues { it.value.size }))
                set(true)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val m = Json.read(text) ?: return
                val (id, path) = (m["id"] as? String ?: return) to (m["path"] as? String ?: return)
                val file = files[path] ?: return
                val to = m["to"] as? Long
                val use = using.compute((m["by"] as? String ?: "Someone") to path) { k, old -> old?.takeIf { it.going } ?: Use(k.first, path, file.size, to != null && isMedia(file.type)) }!!
                senders.execute { send(id, file, m["from"] as? Long ?: 0, to ?: file.size, use) }
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null) }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = lost()
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = lost()
        })
    }

    /** The Wi-Fi is gone, or the computer. Whoever was using a file starts again, so let go and keep trying. */
    private fun lost() {
        set(false)
        calls.forEach { it.cancel() }
        if (!timer.isShutdown) timer.schedule(::connect, 3, TimeUnit.SECONDS)
    }

    private fun set(now: Boolean) {
        connected = now
        changed()
    }

    private fun send(id: String, file: Source, from: Long, to: Long, use: Use) {
        val body = object : RequestBody() {
            override fun contentType() = file.type.toMediaTypeOrNull()
            override fun contentLength() = to - from
            override fun isOneShot() = true
            override fun writeTo(sink: BufferedSink) = file.open(from).use { input ->
                val buffer = ByteArray(64 * 1024)
                var at = from
                while (at < to) {
                    val n = input.read(buffer, 0, minOf(buffer.size.toLong(), to - at).toInt())
                    if (n < 0) throw IOException("the file got shorter")
                    sink.write(buffer, 0, n)
                    at += n
                    use.moved(n, at)
                }
            }
        }
        val call = server.patient.newCall(Request.Builder().url("${server.url}/relay/$id").post(body).build())
        calls += call
        use.begin(from)
        changed()
        try {
            call.execute().close()
        } catch (_: IOException) { // they stopped watching, or the file can't be read any more
        } finally {
            calls -= call
            use.end()
            changed()
        }
    }

    override fun close() {
        timer.execute {
            timer.shutdownNow()
            socket?.close(1000, null)
            calls.forEach { it.cancel() }
            senders.shutdown()
        }
    }

    private companion object {
        fun isMedia(type: String) = type.startsWith("video/") || type.startsWith("audio/")
    }
}
