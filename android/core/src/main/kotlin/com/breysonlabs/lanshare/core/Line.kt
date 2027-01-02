package com.breysonlabs.lanshare.core

import java.io.Closeable
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import okhttp3.HttpUrl
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener

/** A WebSocket that's kept open: when the Wi-Fi or the computer is gone, it tries again until it's closed. */
internal class Line(
    private val server: Server, private val address: HttpUrl,
    private val opened: (WebSocket) -> Unit, private val heard: (Map<String, Any?>) -> Unit, private val lost: () -> Unit,
) : Closeable {
    private val timer: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { Thread(it, "line").apply { isDaemon = true } }
    private var socket: WebSocket? = null // only used on the timer's thread

    /** Is the computer there right now? */
    @Volatile var connected = false
        private set

    init {
        timer.execute(::connect)
    }

    private fun connect() {
        socket = server.patient.newWebSocket(Request.Builder().url(address).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                connected = true
                opened(webSocket)
            }

            override fun onMessage(webSocket: WebSocket, text: String) { Json.read(text)?.let(heard) }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null) }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = again()
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = again()
        })
    }

    private fun again() {
        connected = false
        lost()
        if (!timer.isShutdown) timer.schedule(::connect, 3, TimeUnit.SECONDS)
    }

    override fun close() {
        timer.execute {
            timer.shutdownNow()
            socket?.close(1000, null)
        }
    }
}

/** This phone in the list of nearby devices. What others want from it, such as sending it files, comes in here as messages. */
class Presence(server: Server, name: String, host: Boolean, hidden: Boolean, private val changed: () -> Unit, private val heard: (Map<String, Any?>) -> Unit) : Closeable {
    private val line = Line(
        server,
        server.at("ws", "device").addQueryParameter("name", name).addQueryParameter("kind", "phone")
            .addQueryParameter("host", if (host) "1" else "0").addQueryParameter("hidden", if (hidden) "1" else "0").build(),
        {}, ::listen, { id = null; changed() },
    )

    /** This phone's number there, or null while it isn't connected. */
    @Volatile var id: Long? = null
        private set

    private fun listen(m: Map<String, Any?>) {
        if (m["type"] == "hello") { id = m["id"] as? Long; changed() } else heard(m)
    }

    override fun close() = line.close()
}
