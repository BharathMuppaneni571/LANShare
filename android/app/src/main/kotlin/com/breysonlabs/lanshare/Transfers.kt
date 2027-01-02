package com.breysonlabs.lanshare

import android.content.ContentValues
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import com.breysonlabs.lanshare.core.Device
import com.breysonlabs.lanshare.core.Gone
import com.breysonlabs.lanshare.core.Place
import com.breysonlabs.lanshare.core.Refused
import com.breysonlabs.lanshare.core.Remote
import com.breysonlabs.lanshare.core.Server
import com.breysonlabs.lanshare.core.Source
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.OutputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import okhttp3.Call

enum class State { ASKED, GOING, WAITING, DONE, DECLINED, FAILED }

/** Something that comes to this phone: a file, a folder, or what another device sent. */
class Getting(val title: String, val type: String, val folder: Boolean) {
    val done = AtomicLong()
    @Volatile var size = 0L
    @Volatile var files = 1
    @Volatile var ready = 0
    @Volatile var state = State.GOING
    @Volatile var stopped = false
    val going get() = state == State.GOING || state == State.WAITING
}

/** Files on their way from this phone to another device. */
class Sending(val to: Device, val files: List<Pair<String, Source>>) {
    val sent = ConcurrentHashMap<Int, Long>() // by the file's place in the list
    val calls: MutableSet<Call> = ConcurrentHashMap.newKeySet()
    val size = files.sumOf { it.second.size }
    @Volatile var id: String? = null
    @Volatile var state = State.ASKED
    val going get() = state == State.ASKED || state == State.GOING || state == State.WAITING
}

/** Another device wants to send something. */
class Offer(val server: Server, val id: String, val from: String, val files: List<Pair<String, Long>>)

/** Files that come and go. The lists are used on the main thread, the work is done on others. */
object Transfers {
    private lateinit var app: App
    private val workers = Executors.newFixedThreadPool(3)
    var getting = emptyList<Getting>()
        private set
    var sending = emptyList<Sending>()
        private set
    var offers = emptyList<Offer>()
        private set
    val going get() = offers.isNotEmpty() || getting.any { it.going } || sending.any { it.going }

    fun start(app: App) { this.app = app }

    // ---- coming ----

    private class One(val path: String, val size: Long)

    fun download(place: Place, path: String, size: Long) {
        val name = path.substringAfterLast('/')
        get(Getting(name, typeOf(name), false).apply { this.size = size }) { g ->
            save(g, name, "", shared(place, path, size))
        }
    }

    /** With everything inside it. */
    fun downloadFolder(place: Place, path: String) {
        val name = path.substringAfterLast('/').ifEmpty { place.title }
        get(Getting(name, "", true)) { g ->
            val all = ArrayList<One>()
            val todo = ArrayDeque(listOf(path))
            while (todo.isNotEmpty() && !g.stopped) {
                val dir = todo.removeFirst()
                for (e in retry(g) { now(place).let { (server, here) -> server.list(here, dir) } }) {
                    val inside = if (dir.isEmpty()) e.name else "$dir/${e.name}"
                    if (e.folder) todo += inside else all += One(inside, e.size)
                }
                g.files = all.size
            }
            g.size = all.sumOf { it.size }
            for (f in all) {
                val rest = if (path.isEmpty()) f.path else f.path.removePrefix("$path/")
                save(g, rest.substringAfterLast('/'), "$name/${rest.substringBeforeLast('/', "")}", shared(place, f.path, f.size))
                g.ready++
            }
            null
        }
    }

    /** The share may have another number by now, or be with another host for a while. */
    private fun now(place: Place): Pair<Server, Place> {
        val server = Hub.server ?: throw IOException("nowhere")
        return server to (server.places().let { all -> all.find { it.id == place.id && it.name == place.name } ?: all.find { it.name == place.name } } ?: throw IOException("not there now"))
    }

    private fun shared(place: Place, path: String, size: Long) = object : Source {
        override val size = size
        override val type = typeOf(path)
        override fun open(from: Long) = now(place).let { (server, here) -> Remote(server, here, path, size, type).open(from) }
    }

    private fun get(g: Getting, work: (Getting) -> Uri?) {
        getting = listOf(g) + getting
        Hub.changed()
        workers.execute {
            val uri = try {
                work(g)
            } catch (_: IOException) {
                g.state = State.FAILED
                null
            }
            Hub.main.post {
                if (g.stopped) getting = getting - g
                else if (g.state != State.FAILED) {
                    g.state = State.DONE
                    getting = getting - g
                    Hub.store.got = listOf(Got(g.title, uri?.toString(), g.type, g.size, System.currentTimeMillis())) + Hub.store.got
                }
                Hub.changed()
            }
        }
    }

    /** Tries again and again while the Wi-Fi or the other device is away, `most` times at the most. */
    private fun <T> retry(g: Getting, most: Int = Int.MAX_VALUE, what: () -> T): T {
        var tries = 0
        while (true) {
            if (g.stopped) throw IOException("stopped")
            try {
                return what().also { g.state = State.GOING }
            } catch (e: IOException) {
                if (e is Gone || e is NoRoom || g.stopped || ++tries == most) throw e
                g.state = State.WAITING
                Hub.changed()
                Thread.sleep(3000)
            }
        }
    }

    /** Writes a file next to the others in Downloads, and carries on where it was after a break. */
    private fun save(g: Getting, name: String, folder: String, file: Source, most: Int = Int.MAX_VALUE): Uri {
        val target = Target.make(app, clean(name), folder.split('/').map(::clean).filter { it.isNotEmpty() }, typeOf(name))
        try {
            val out = target.out
            var at = 0L
            val buffer = ByteArray(128 * 1024)
            while (at < file.size) retry(g, most) {
                file.open(at).use { input ->
                    g.state = State.GOING
                    while (at < file.size) {
                        if (g.stopped) throw IOException("stopped")
                        val n = input.read(buffer, 0, minOf(buffer.size.toLong(), file.size - at).toInt())
                        if (n < 0) throw IOException("the file got shorter")
                        try { out.write(buffer, 0, n) } catch (_: IOException) { throw NoRoom() }
                        at += n
                        g.done.addAndGet(n.toLong())
                    }
                }
            }
            out.close()
            return target.keep()
        } catch (e: IOException) {
            target.drop()
            if (e is NoRoom) Hub.main.post { Hub.tell(app.getString(R.string.no_room)) }
            throw e
        }
    }

    private class NoRoom : IOException("the phone is full")

    fun stop(g: Getting) {
        g.stopped = true
        getting = getting - g
        Hub.changed()
    }

    // ---- offers from others ----

    fun offered(from: Server, m: Map<String, Any?>) {
        val files = (m["files"] as? List<*>).orEmpty().mapNotNull { f -> (f as? Map<*, *>)?.let { (it["name"] as? String ?: return@let null) to (it["size"] as? Long ?: 0) } }
        val o = Offer(from, m["id"] as? String ?: return, m["from"] as? String ?: "", files)
        if (!Hub.store.accepts || files.isEmpty()) Hub.work.execute { try { from.accept(o.id, false) } catch (_: IOException) { /* it's gone */ } } else offers = offers + o
    }

    fun answer(o: Offer, yes: Boolean) {
        offers = offers - o
        Hub.changed()
        if (!yes) return Hub.work.execute { try { o.server.accept(o.id, false) } catch (_: IOException) { /* it's gone */ } }
        val (name, _) = o.files.first()
        val title = if (o.files.size == 1) name else app.resources.getQuantityString(R.plurals.files_from, o.files.size, count(o.files.size), o.from)
        get(Getting(title, typeOf(name).takeIf { o.files.size == 1 }.orEmpty(), false).apply { files = o.files.size; size = o.files.sumOf { it.second } }) { g ->
            if (!o.server.accept(o.id, true)) throw Gone()
            val all = o.files.mapIndexed { i, (file, size) -> save(g, file, "", o.server.offered(o.id, i, size, typeOf(file)), 4).also { g.ready++ } }
            all.singleOrNull()
        }
    }

    // ---- going ----

    fun send(to: Device, files: List<Pair<String, Source>>) {
        if (files.size > 1000) return Hub.tell(app.getString(R.string.too_many))
        val s = Sending(to, files)
        sending = listOf(s) + sending.filter { it.going || it.to != to }
        Hub.changed()
        if (to.id == 0L) return workers.execute { toComputer(s) }
        Hub.work.execute {
            try {
                val me = me(s)
                s.id = (Hub.server ?: throw IOException("nowhere")).offer(me, to, files)
                Hub.main.post { early.toList().also { early.clear() }.forEach { (from, m) -> if (m["type"] == "answer") answered(from, m) else pulled(from, m) } }
            } catch (_: IOException) {
                s.state = State.FAILED
            }
            Hub.changed()
        }
    }

    /** While a file was picked, another app was open and this phone wasn't there for the others: it takes a moment to be back. */
    private fun me(s: Sending): Long {
        repeat(75) {
            Hub.myId?.let { return it }
            if (!s.going) throw IOException("stopped")
            Thread.sleep(200)
        }
        throw IOException("not connected")
    }

    /** What the other device said before the computer told this phone the number of what it sends. */
    private val early = ArrayList<Pair<Server, Map<String, Any?>>>()

    private fun of(from: Server, m: Map<String, Any?>): Sending? {
        sending.find { it.id != null && it.id == m["id"] }?.let { return it }
        if (sending.any { it.id == null && it.going && it.to.id != 0L }) early += from to m
        return null
    }

    /** The computer puts them in its own Downloads, without asking. */
    private fun toComputer(s: Sending) {
        s.state = State.GOING
        val from = Hub.store.phone
        try {
            for ((i, f) in s.files.withIndex()) {
                var tries = 0
                while (s.state != State.FAILED) try {
                    val call = (Hub.server ?: throw IOException("nowhere")).toComputer(from, f.first, f.second) { _, at -> s.sent[i] = at } ?: break
                    s.calls += call
                    val fine = call.execute().use { it.isSuccessful }
                    s.calls -= call
                    if (fine) { s.sent[i] = f.second.size; break }
                    throw IOException("start again")
                } catch (e: IOException) {
                    if (e is Refused || ++tries == 20) throw e
                    Thread.sleep(3000)
                }
            }
            if (s.state != State.FAILED) s.state = State.DONE
        } catch (e: IOException) {
            s.state = State.FAILED
            if (e is Refused) Hub.main.post { Hub.tell(e.message.orEmpty()) }
        }
        Hub.changed()
    }

    fun answered(from: Server, m: Map<String, Any?>) {
        val s = of(from, m) ?: return
        s.state = if (m["accept"] == true) State.GOING else State.DECLINED
    }

    /** The other device wants file `i` now. */
    fun pulled(from: Server, m: Map<String, Any?>) {
        val s = of(from, m)?.takeIf { it.going } ?: return
        val (i, token) = (m["i"] as? Long ?: return).toInt() to (m["token"] as? String ?: return)
        val file = s.files.getOrNull(i)?.second ?: return
        Hub.work.execute {
            val call = from.hand(token, file) { _, at -> s.sent[i] = at }
            s.calls += call
            val fine = try { call.execute().use { it.isSuccessful } } catch (_: IOException) { false }
            s.calls -= call
            if (fine && s.files.indices.all { s.sent[it] == s.files[it].second.size }) s.state = State.DONE
            else if (!fine) Hub.main.postDelayed({ if (s.calls.isEmpty() && s.state == State.GOING) { s.state = State.FAILED; Hub.changed() } }, 15_000) // it may ask again
            Hub.changed()
        }
    }

    fun stop(s: Sending) {
        if (s.going) s.state = State.FAILED
        s.calls.forEach { it.cancel() }
        sending = sending - s
        Hub.changed()
    }

    fun stopAll() {
        getting.forEach { it.stopped = true }
        sending.forEach(::stop)
        offers.forEach { answer(it, false) }
    }

    /** Names come from other devices, and may not lead out of the folder. */
    private fun clean(name: String) = name.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().trimStart('.').take(200)

    /** A new file in Downloads/LAN Share. Others see it only once it's complete. */
    private abstract class Target(val out: OutputStream) {
        abstract fun keep(): Uri
        abstract fun drop()

        companion object {
            fun make(app: Context, name: String, folders: List<String>, type: String): Target {
                val path = (listOf("LAN Share") + folders).joinToString("/")
                return if (Build.VERSION.SDK_INT >= 29) InStore.make(app, name.ifEmpty { "file" }, path, type) else InFolder.make(app, name.ifEmpty { "file" }, path, type)
            }
        }
    }

    @android.annotation.TargetApi(29)
    @Suppress("UseRequiresApi") // that one is in a library
    private class InStore(private val app: Context, private val uri: Uri, out: OutputStream) : Target(out) {
        override fun keep(): Uri {
            app.contentResolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            return uri
        }

        override fun drop() {
            try { out.close() } catch (_: IOException) { /* that's fine */ }
            app.contentResolver.delete(uri, null, null)
        }

        companion object {
            fun make(app: Context, name: String, path: String, type: String): Target {
                val about = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, name)
                    put(MediaStore.Downloads.MIME_TYPE, type)
                    put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$path")
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                try {
                    val uri = app.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about) ?: throw NoRoom()
                    return InStore(app, uri, app.contentResolver.openOutputStream(uri) ?: throw NoRoom())
                } catch (e: RuntimeException) { // Android didn't like the name, or there is no storage
                    throw IOException(e)
                }
            }
        }
    }

    /** Android 9 and older. */
    private class InFolder(private val app: Context, private val file: File, private val type: String) : Target(FileOutputStream(file)) {
        override fun keep(): Uri {
            var uri: Uri? = null
            val seen = CountDownLatch(1)
            MediaScannerConnection.scanFile(app, arrayOf(file.path), arrayOf(type)) { _, at -> uri = at; seen.countDown() }
            seen.await(10, TimeUnit.SECONDS)
            return uri ?: Uri.fromFile(file)
        }

        override fun drop() {
            try { out.close() } catch (_: IOException) { /* that's fine */ }
            file.delete()
        }

        companion object {
            fun make(app: Context, name: String, path: String, type: String): Target {
                @Suppress("DEPRECATION") // newer versions use InStore
                val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), path)
                dir.mkdirs()
                val (stem, end) = name.substringBeforeLast('.') to name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
                val file = generateSequence(0) { it + 1 }.map { File(dir, if (it == 0) name else "$stem ($it)$end") }.first { !it.exists() }
                return InFolder(app, file, type)
            }
        }
    }
}

/** From the end of a file's name, with a few that Android doesn't know everywhere. */
fun typeOf(name: String): String {
    val end = name.substringAfterLast('.', "").lowercase()
    return when (end) {
        "mkv" -> "video/x-matroska"
        "flac" -> "audio/flac"
        "opus" -> "audio/opus"
        "ts" -> "video/mp2t"
        else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(end) ?: "application/octet-stream"
    }
}
