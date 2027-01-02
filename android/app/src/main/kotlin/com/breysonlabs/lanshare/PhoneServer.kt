package com.breysonlabs.lanshare

import android.content.Context
import android.net.wifi.WifiManager
import android.util.Log
import java.io.File
import java.io.IOException
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket

/**
 * LAN Share itself, running on this phone: the same program as on a computer, without its window.
 * The app gives it files the same way as it does to a computer, so it never touches them itself.
 */
class PhoneServer(context: Context) {
    private val files = context.filesDir
    private val cache = context.cacheDir
    private val program = File(context.applicationInfo.nativeLibraryDir, "liblanshare.so") // Android lets apps run programs only from there, and only with such a name
    private val multicast = context.getSystemService(WifiManager::class.java).createMulticastLock("lanshare:server").apply { setReferenceCounted(false) } // TVs ask everyone at once
    private var process: Process? = null

    /** An app that was built without Rust doesn't have it. */
    val there get() = program.exists()

    val port: Int by lazy {
        (8080..8099).firstOrNull { port -> try { ServerSocket(port).close(); true } catch (_: IOException) { false } } ?: 8080
    }
    val local get() = "http://127.0.0.1:$port"

    /** What others open, or null without a home network. */
    fun address(): String? = home()?.let { "http://$it:$port" }

    /** Is that this phone? It can have more than one address, such as with its hotspot on. */
    fun mine(url: String) = homes().any { url == "http://$it:$port" }

    val running get() = process?.isAlive == true

    /** With no folders, and the settings it had last time, such as who was let in. */
    @Synchronized fun start(name: String) {
        if (running) return
        try {
            process = ProcessBuilder(program.path, "--no-window", "--port", "$port")
                .apply { environment() += mapOf("HOME" to files.path, "TMPDIR" to cache.path, "COMPUTERNAME" to name) }
                .redirectErrorStream(true).redirectOutput(File(cache, "server.log")).start()
            multicast.acquire()
        } catch (e: IOException) {
            Log.e("LANShare", "the server didn't start", e)
        }
    }

    @Synchronized fun stop() {
        process?.destroy()
        process = null
        if (multicast.isHeld) multicast.release()
    }

    private companion object {
        /** This phone's address on the Wi-Fi, a cable, or its own hotspot; not the one on the mobile network. */
        fun home() = homes().firstOrNull()
        fun homes() = try {
            NetworkInterface.getNetworkInterfaces().toList()
                .filter { it.isUp && Regex("(wlan|swlan|ap|softap|eth|rndis)\\d*").matches(it.name) }
                .flatMap { it.inetAddresses.toList() }.filter { it is Inet4Address && it.isSiteLocalAddress }.mapNotNull { it.hostAddress }
        } catch (_: IOException) {
            emptyList()
        }
    }
}
