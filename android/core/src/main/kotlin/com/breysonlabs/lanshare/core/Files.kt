package com.breysonlabs.lanshare.core

import java.io.Closeable
import java.io.FilterInputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList

/** A file on the phone, or on another device. */
interface Source {
    val size: Long
    val type: String

    /** The file from byte `from` on. Throws only an IOException. */
    fun open(from: Long): InputStream
}

/** A file that isn't there any more, so trying again is no use. */
class Gone : IOException("it's not there any more")

/** A file that another device shares. */
class Remote(private val server: Server, val place: Place, val path: String, override val size: Long, override val type: String) : Source {
    override fun open(from: Long) = server.read(server.file(place, path), from)
}

/** Skips to `from` in a stream that can only be read from its start. */
internal fun InputStream.from(from: Long): InputStream {
    var left = from
    val buffer = ByteArray(64 * 1024)
    while (left > 0) {
        val n = read(buffer, 0, minOf(buffer.size.toLong(), left).toInt())
        if (n < 0) throw IOException("the file got shorter")
        left -= n
    }
    return this
}

/**
 * Reads any part of a file, as players do. They go back and forth between the sound and the picture, which can be far apart,
 * so a few streams are kept open instead of asking anew each time.
 */
class Seeker(private val source: Source) : Closeable {
    private class Cursor(val input: InputStream, var at: Long)

    private val cursors = CopyOnWriteArrayList<Cursor>() // the one that was used last is last
    @Volatile private var closed = false
    val size get() = source.size

    /** As many bytes as there are, up to `n`; -1 after the end. */
    @Synchronized fun read(from: Long, into: ByteArray, offset: Int, n: Int): Int {
        if (from >= size) return -1
        val want = minOf(n.toLong(), size - from).toInt()
        var got = 0
        var tries = 0
        while (got < want) {
            if (closed) throw IOException("closed")
            val at = from + got
            var c: Cursor? = null
            try {
                c = cursors.find { at - it.at in 0..NEAR } ?: Cursor(source.open(at), at).also { if (cursors.size == MOST) cursors.removeAt(0).input.close() }
                cursors.remove(c)
                if (at > c.at) { c.input.from(at - c.at); c.at = at }
                val one = c.input.read(into, offset + got, want - got)
                if (one < 0) throw IOException("the file got shorter")
                got += one
                c.at += one
                cursors += c
            } catch (e: IOException) { // the Wi-Fi blinked
                c?.input?.close()
                if (e is Gone || ++tries == 3) throw e
                Thread.sleep(tries * 500L)
            }
        }
        return got
    }

    /** Also ends a read that is waiting for the network. */
    override fun close() {
        closed = true
        cursors.forEach { it.input.close() }
        cursors.clear()
    }

    private companion object {
        const val NEAR = 512 * 1024L
        const val MOST = 3
    }
}

/** What's left of a file, which ends the connection when it's closed. */
internal class Rest(input: InputStream, private val end: () -> Unit) : FilterInputStream(input) {
    override fun close() {
        end() // first: reading the rest of a film to its end would take a while
        try {
            super.close()
        } catch (_: IOException) { // it was cut off, as it should be
        }
    }
}
