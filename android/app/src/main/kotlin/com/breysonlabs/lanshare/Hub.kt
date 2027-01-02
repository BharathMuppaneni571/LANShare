package com.breysonlabs.lanshare

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import com.breysonlabs.lanshare.core.Computer
import com.breysonlabs.lanshare.core.Finder
import com.breysonlabs.lanshare.core.Gate
import com.breysonlabs.lanshare.core.Guest
import com.breysonlabs.lanshare.core.Rules
import com.breysonlabs.lanshare.core.Server
import com.breysonlabs.lanshare.core.Share
import com.breysonlabs.lanshare.core.Source
import java.io.IOException
import java.net.InetAddress
import java.net.Socket
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.SocketFactory

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        Hub.start(this)
    }
}

enum class Screen { COMPUTER, PICK, SHARING }

class Shared(val pick: Pick, val files: Map<String, Source>) {
    /** Null until the server on this phone has started. */
    var share: Share? = null
    val connected get() = share?.connected == true
}

/** "This phone" in the list of computers: sharing without one. */
val Computer.isPhone get() = url == "self:"

/**
 * What the app is doing, whether or not its window is open. Everything here is used on the main thread only;
 * what has to wait for the network or for a big folder runs on `work` and posts its answer back.
 */
object Hub {
    private lateinit var app: App
    lateinit var store: Store
        private set
    private val main = Handler(Looper.getMainLooper())
    private val work = Executors.newCachedThreadPool()
    private val watchers = LinkedHashSet<() -> Unit>()
    private val told = AtomicBoolean()

    var screen = Screen.COMPUTER

    /** Computers that said they're there. */
    var nearby = emptyList<Computer>()
        private set

    /** Picked on the first screen, and what it said: null before it was asked. */
    var chosen: Computer? = null
        private set
    var gate: Gate? = null
        private set
    var pinError: String? = null
        private set
    var busy = false
        private set

    /** LAN Share on this phone. */
    lateinit var own: PhoneServer
        private set
    private lateinit var ownServer: Server
    lateinit var thisPhone: Computer
        private set

    /** The computer went away, and this phone took over until it's back. */
    var standsIn = false
        private set
    val serving get() = standsIn || computer?.isPhone == true

    /** The computer's settings, which are kept to while this phone stands in for it. */
    private var rules: Rules? = null

    /** Devices that ask this phone to be let in. */
    var guests = emptyList<Guest>()
        private set

    /** The computer that shares go to. */
    var computer: Computer? = null
        private set
    private var server: Server? = null

    var shares = emptyList<Shared>()
        private set

    /** The folder that is being read, by name, or "" when it has none yet. */
    var reading: String? = null
        private set

    /** Something to tell the person once. */
    var notice: String? = null

    @Volatile private var turn = 0 // a newer question makes the answer to an older one worthless
    private var finder: Finder? = null
    private val multicast by lazy { app.getSystemService(WifiManager::class.java).createMulticastLock("lanshare").apply { setReferenceCounted(false) } }

    fun start(app: App) {
        this.app = app
        store = Store(app)
        own = PhoneServer(app)
        ownServer = Server(own.local, store)
        thisPhone = Computer(app.getString(R.string.this_phone), "self:")
        computer = store.computer?.let { if (!it.isPhone) it else if (own.there) thisPhone else null }
        chosen = computer
        computer?.let { server = reach(it); screen = Screen.PICK }
    }

    // ---- telling the screens ----

    fun watch(w: () -> Unit) { watchers += w }
    fun unwatch(w: () -> Unit) { watchers -= w }

    /** From any thread. Many changes at once are told once. */
    fun changed() {
        if (told.compareAndSet(false, true)) main.post {
            told.set(false)
            watchers.toList().forEach { it() }
        }
    }

    // ---- the computer ----

    /** The window is open: listen for computers, and see whether ours still lets us in. */
    fun front() {
        multicast.acquire() // without it, Wi-Fi drops what is said to everyone
        finder = try {
            Finder { list -> main.post { heard(list) } }
        } catch (_: IOException) { // another app listens there; an address can still be typed
            null
        }
        computer?.let { connect(it) }
    }

    fun back() {
        finder?.close()
        finder = null
        multicast.release()
    }

    private fun heard(all: List<Computer>) {
        val list = all.filter { it.url != own.address() } // this phone hears itself too
        nearby = list
        list.find { it.url == computer?.url }?.let { // an address that was typed gets its name, and a new name shows too
            if (chosen == computer) chosen = it
            if (it != computer) store.computer = it
            computer = it
        }
        val now = chosen
        if (now == null) chosen = list.singleOrNull()
        else if (gate == Gate.UNREACHABLE && list.none { it.url == now.url }) list.find { it.name == now.name }?.let(::choose) // the router gave it another address
        changed()
    }

    fun choose(c: Computer) {
        turn++
        chosen = c
        gate = null
        pinError = null
        busy = false
        changed()
    }

    fun connect(c: Computer, pin: String? = null) {
        if (c != chosen) choose(c)
        val mine = ++turn
        if (c.isPhone) return answered(c, ownServer, Gate.OPEN, null, null)
        busy = true
        changed()
        val (server, phone) = reach(c) to store.phone
        work.execute {
            val wrong = pin?.let(server::enter)
            do {
                var gate = if (wrong != null) Gate.ASKS_PIN else server.knock(phone)
                val rules = if (gate == Gate.OPEN) server.rules() else null
                if (gate == Gate.OPEN && pin != null) store.keepPin(c.url, pin)
                if (rules?.pin == true && store.pin(c.url) == null) gate = Gate.ASKS_PIN // let in by an earlier version of the app, which didn't keep it
                main.post { if (mine == turn) answered(rules?.name?.ifBlank { null }?.let { Computer(it, c.url) } ?: c, server, gate, wrong, rules) }
                if (gate == Gate.WAITING) Thread.sleep(2000)
            } while (gate == Gate.WAITING && mine == turn)
        }
    }

    private fun answered(c: Computer, now: Server, said: Gate, wrong: String?, theirs: Rules?) {
        if (chosen?.url == c.url) chosen = c
        gate = said
        pinError = wrong
        busy = false
        if (said == Gate.OPEN) {
            val other = computer?.url != c.url
            computer = c
            store.computer = c
            rules = theirs
            if (other || server == null) {
                server = now
                standsIn = false
                again()
            }
            if (screen == Screen.COMPUTER) screen = if (shares.isEmpty()) Screen.PICK else Screen.SHARING
        } else if (c.url == computer?.url && (said != Gate.UNREACHABLE || shares.isEmpty())) {
            screen = Screen.COMPUTER
        }
        changed()
    }

    private fun reach(c: Computer) = if (c.isPhone) ownServer else Server(c.url, store, HomeSockets(app.getSystemService(ConnectivityManager::class.java)))

    // ---- standing in for the computer ----

    private val guard = Runnable { look() }
    private var goneSince = 0L
    private var backTimes = 0
    private var looking = false

    private var askedRules = 0L

    /** Never with less protection than the computer has. */
    private fun canStandIn(): Boolean {
        val now = rules ?: return false
        return own.there && own.address() != null && !(now.pin && computer?.let { store.pin(it.url) } == null)
    }

    /** The PIN or the other settings may have changed at the computer since this phone connected. */
    private fun refreshRules() {
        val (to, name) = (server ?: return) to store.phone
        work.execute {
            val said = to.knock(name)
            val theirs = if (said == Gate.OPEN) to.rules() else null
            main.post {
                if (to !== server || standsIn) return@post
                if (theirs != null) rules = theirs
                else if (said != Gate.OPEN && said != Gate.UNREACHABLE) rules = null // it has a new PIN that this phone doesn't know
            }
        }
    }

    /** Every few seconds while something is shared: is the computer still there, or there again? */
    private fun look() {
        main.removeCallbacks(guard)
        if (shares.isEmpty()) return
        main.postDelayed(guard, 3000)
        val c = computer ?: return
        val now = SystemClock.elapsedRealtime()
        if (c.isPhone || looking) return
        if (!standsIn) {
            if (shares.any { it.connected }) {
                goneSince = now
                if (now - askedRules > 30_000) { askedRules = now; refreshRules() }
            } else if (now - goneSince > 9000 && canStandIn()) { // long enough for the computer to start LAN Share again, or to change to a new version
                standsIn = true
                backTimes = 0
                again()
                changed()
            }
            return
        }
        val (to, name, asks) = Triple(server ?: return, store.phone, rules?.approve == true)
        looking = true
        work.execute {
            val there = to.knock(name) == Gate.OPEN
            val waiting = if (asks) ownServer.guests() else emptyList()
            main.post {
                looking = false
                backTimes = if (there) backTimes + 1 else 0
                if (standsIn && backTimes >= 2) {
                    standsIn = false
                    goneSince = SystemClock.elapsedRealtime()
                    again()
                }
                guests = if (standsIn) waiting else emptyList()
                changed()
            }
        }
    }

    fun answer(guest: Guest, allow: Boolean) {
        guests = guests - guest
        changed()
        work.execute { ownServer.answer(guest, allow) }
    }

    // ---- sharing ----

    fun rename(name: String) {
        store.phone = name
        again()
        changed()
    }

    /** Starts everything again: somewhere else, or because the phone has a new name. */
    private fun again() {
        shares.forEach { it.share?.close(); it.share = null }
        place()
    }

    /** Connects what isn't connected yet, to the computer or to the server on this phone. That one runs only while it's needed. */
    private fun place() {
        if (shares.isEmpty() || !serving) own.stop()
        if (shares.isEmpty()) return
        val to = computer ?: return
        if (!serving) return open(server ?: return, if (canStandIn()) own.address() else null)
        val (name, pin) = store.phone to if (standsIn) store.pin(to.url).orEmpty() else ""
        val like = rules.takeIf { standsIn } ?: Rules(name, pin = false, approve = false, tv = true) // everyone on the Wi-Fi, as the screen says
        work.execute {
            own.start(name)
            val up = ownServer.setUp(pin, like)
            main.post {
                if (!serving || computer?.url != to.url || shares.isEmpty()) return@post place()
                if (up) open(ownServer, to.url.takeIf { standsIn }) else notice = app.getString(R.string.not_started)
                changed()
            }
        }
    }

    private fun open(to: Server, next: String?) =
        shares.forEach { if (it.share == null) it.share = Share(to, store.phone, it.pick.title, it.files, next, ::changed) }

    fun share(pick: Pick) = share(pick.title, pick.folder, pick.uris.map(Uri::parse))

    fun share(name: String, folder: Boolean, uris: List<Uri>) {
        if (reading != null || uris.isEmpty()) return
        if (shares.any { it.pick.uris == uris.map(Uri::toString) }) {
            screen = Screen.SHARING
            return changed()
        }
        reading = name
        changed()
        work.execute {
            val found = try {
                val from = PhoneFiles(app.contentResolver)
                if (folder) from.folder(uris.single()) else from.files(uris) { app.resources.getQuantityString(R.plurals.files_count, it, count(it)) }
            } catch (_: IOException) {
                null
            }
            main.post { read(name, uris, found) }
        }
    }

    private fun read(name: String, uris: List<Uri>, found: Found?) {
        reading = null
        if (found == null) {
            notice = app.getString(R.string.gone, name.ifEmpty { app.getString(R.string.files) })
            remember(store.before.filter { it.uris != uris.map(Uri::toString) })
        } else if (found.files.isEmpty()) {
            notice = app.getString(R.string.nothing_inside, found.pick.title)
        } else if (computer != null) {
            if (shares.isEmpty()) goneSince = SystemClock.elapsedRealtime()
            shares = shares + Shared(found.pick, found.files)
            place()
            look()
            if (uris.size <= 50) remember(listOf(found.pick) + store.before.filter { it.uris != found.pick.uris }) // Android lets an app keep only so many files
            screen = Screen.SHARING
            app.startForegroundService(Intent(app, ShareService::class.java))
        }
        changed()
    }

    /** Keeps the newest few, and gives back Android's permission for the rest. */
    private fun remember(list: List<Pick>) {
        val (old, now) = store.before to list.take(8)
        store.before = now
        val keep = (now + shares.map { it.pick }).flatMapTo(HashSet()) { it.uris }
        for (uri in old.flatMap { it.uris }) if (uri !in keep) try {
            app.contentResolver.releasePersistableUriPermission(Uri.parse(uri), Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) { // it was gone already
        }
    }

    fun stop(s: Shared) {
        s.share?.close()
        shares = shares - s
        if (shares.isEmpty()) {
            standsIn = false
            guests = emptyList()
            own.stop()
        }
        if (shares.isEmpty() && screen == Screen.SHARING) screen = Screen.PICK
        changed()
    }

    fun stopAll() = shares.forEach(::stop)
}

/** Connections over the home network, even when the phone would rather use mobile data because the Wi-Fi has no internet. */
private class HomeSockets(private val networks: ConnectivityManager) : SocketFactory() {
    override fun createSocket() = Socket().also { socket ->
        @Suppress("DEPRECATION") // the new way only tells about changes, and this has to know now
        val home = networks.allNetworks.find { n ->
            networks.getNetworkCapabilities(n)?.let { c -> !c.hasTransport(NetworkCapabilities.TRANSPORT_VPN) && (c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) } == true
        }
        try {
            home?.bindSocket(socket)
        } catch (_: IOException) { // a VPN that wants everything; try the usual way
        }
    }

    override fun createSocket(host: String, port: Int) = throw UnsupportedOperationException()
    override fun createSocket(host: String, port: Int, local: InetAddress, localPort: Int) = throw UnsupportedOperationException()
    override fun createSocket(host: InetAddress, port: Int) = throw UnsupportedOperationException()
    override fun createSocket(host: InetAddress, port: Int, local: InetAddress, localPort: Int) = throw UnsupportedOperationException()
}

fun Context.size(bytes: Long): String = android.text.format.Formatter.formatShortFileSize(this, bytes)
fun count(n: Int): String = java.text.NumberFormat.getIntegerInstance().format(n)
fun Context.about(p: Pick): String = if (p.count == 1 && !p.folder) size(p.size) else "${resources.getQuantityString(R.plurals.files_count, p.count, count(p.count))} · ${size(p.size)}"
