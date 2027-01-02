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
import com.breysonlabs.lanshare.core.Device
import com.breysonlabs.lanshare.core.Finder
import com.breysonlabs.lanshare.core.Gate
import com.breysonlabs.lanshare.core.Guest
import com.breysonlabs.lanshare.core.Note
import com.breysonlabs.lanshare.core.Place
import com.breysonlabs.lanshare.core.Presence
import com.breysonlabs.lanshare.core.Rules
import com.breysonlabs.lanshare.core.Server
import com.breysonlabs.lanshare.core.Share
import com.breysonlabs.lanshare.core.Shut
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

class Shared(val pick: Pick, val files: Map<String, Source>) {
    /** Null until the server on this phone has started. */
    var share: Share? = null
    val connected get() = share?.connected == true
}

/** "This phone" in the list of computers: LAN Share without one. */
val Computer.isPhone get() = url == "self:"

/**
 * What the app is connected to and what it shares, whether or not its window is open. Everything here is used on the main
 * thread only; what has to wait for the network or for a big folder runs on `work` and posts its answer back.
 */
object Hub {
    private lateinit var app: App
    lateinit var store: Store
        private set
    val main = Handler(Looper.getMainLooper())
    val work = Executors.newCachedThreadPool()
    private val watchers = LinkedHashSet<() -> Unit>()
    private val told = AtomicBoolean()

    /** Is the window open? */
    @Volatile private var inFront = false
    val isOpen get() = inFront

    /** The person said stop: then nothing goes on until the app is opened again. */
    private var resting = false

    /** Something goes on that has to go on with the window closed. */
    val busy get() = !resting && (shares.isNotEmpty() || serving || becoming || Transfers.going || Player.goesOn || Lent.going)
    private val awake get() = inFront || busy

    // ---- choosing a computer ----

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
    var asking = false
        private set
    private var pairing = false // it came from a QR code

    // ---- connected ----

    /** LAN Share on this phone. */
    lateinit var own: PhoneServer
        private set
    private lateinit var ownServer: Server
    lateinit var thisPhone: Computer
        private set

    /** The host that was chosen: a computer, or this phone. */
    var computer: Computer? = null
        private set

    /** The host went away, and this phone or another one took over until it's back. */
    var standing: Computer? = null
        private set
    val at get() = standing ?: computer
    val serving get() = at?.isPhone == true
    val standsIn get() = standing?.isPhone == true

    /** What the app talks to now. Also read by other threads. */
    @Volatile var server: Server? = null
        private set

    /** Did it answer the last time? Null before the first time. */
    var there: Boolean? = null
        private set

    /** The chosen computer's settings, which are kept to while this phone stands in for it. */
    private var rules: Rules? = null

    /** What others share, or null while that isn't known yet. */
    var places: List<Place>? = null
        private set
    var devices = emptyList<Device>()
        private set
    var notes = emptyList<Note>()
        private set

    /** Devices that ask this phone to be let in. */
    var guests = emptyList<Guest>()
        private set
    private var presence: Presence? = null
    val myId get() = presence?.id

    // ---- what this phone shares ----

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
        Transfers.start(app)
        Player.start(app)
        own = PhoneServer(app)
        ownServer = Server(own.local, store)
        thisPhone = Computer(app.getString(R.string.this_phone), "self:")
        computer = store.computer?.let { if (!it.isPhone) it else if (own.there) thisPhone else null }
        chosen = computer
        server = computer?.let(::reach)
        heirs = store.heirs
        if (computer != null) Screens.only(Screen.Home)
    }

    // ---- telling the screens ----

    fun watch(w: () -> Unit) { watchers += w }
    fun unwatch(w: () -> Unit) { watchers -= w }

    /** From any thread. Many changes at once are told once. */
    fun changed() {
        if (told.compareAndSet(false, true)) main.post {
            told.set(false)
            if (busy && inFront && !ShareService.running) app.startForegroundService(Intent(app, ShareService::class.java))
            watchers.toList().forEach { it() }
        }
    }

    fun tell(text: String) {
        notice = text
        changed()
    }

    /** The window is open: listen for computers, and see what's new. */
    fun front() {
        val slept = !awake
        inFront = true
        resting = false
        multicast.acquire() // without it, Wi-Fi drops what is said to everyone
        finder = try {
            Finder { list -> main.post { heard(list) } }
        } catch (_: IOException) { // another app listens there; an address can still be typed
            null
        }
        if (slept) {
            goneSince = SystemClock.elapsedRealtime() // nobody looked while the app was closed
            server?.let { s -> work.execute(s::wake) }
        }
        if (server != null) { place(); look() }
        if (Screens.now == Screen.Choose && gate == Gate.UNREACHABLE) chosen?.let(::connect)
        changed()
    }

    fun back() {
        inFront = false
        finder?.close()
        finder = null
        multicast.release()
        if (!awake) sleep()
    }

    /** With the window closed and nothing going on, this phone isn't there for others any more. */
    fun sleep() {
        shares.forEach { it.share?.close(); it.share = null }
        presence?.close()
        presence = null
        main.removeCallbacks(beat)
        own.stop()
    }

    private fun heard(all: List<Computer>) {
        val list = all.filter { !own.mine(it.url) } // this phone hears itself too
        nearby = list
        list.find { it.url == computer?.url }?.let { // an address that was typed gets its name, and a new name shows too
            if (chosen == computer) chosen = it
            if (it != computer) store.computer = it
            computer = it
        }
        val now = chosen
        if (now == null) chosen = list.singleOrNull()
        else if (Screens.now == Screen.Choose) { if (gate == Gate.UNREACHABLE) elsewhere(now, list) }
        else if (there == false || standing != null) computer?.let { elsewhere(it, list) }
        changed()
    }

    /**
     * The router may have given it another address, so go to the one with the same name. Any device can call itself that,
     * so what's shared, or was behind a PIN, doesn't move there without asking.
     */
    private fun elsewhere(c: Computer, all: List<Computer>) {
        if (c.isPhone || asking || pairAsk != null || all.any { it.url == c.url }) return
        val same = all.find { it.name == c.name && it.url !in declined } ?: return
        if (shares.isEmpty() && !serving && store.pin(c.url) == null) connect(same) else pairAsk = same
    }

    /** Addresses that the person said no to. */
    private val declined = HashSet<String>()

    fun stayHere() {
        pairAsk?.let { declined += it.url }
        pairAsk = null
        changed()
    }

    fun choose(c: Computer) {
        turn++
        chosen = c
        gate = null
        pinError = null
        asking = false
        changed()
    }

    /** A QR code was scanned. Sharing isn't moved to another computer without asking, since any web page could send the app here. */
    var pairAsk: Computer? = null

    fun pair(url: String) {
        val c = nearby.find { it.url == url } ?: Computer(Computer("", url).address.substringBefore(':'), url)
        if (own.mine(url)) return
        if (at?.url == url && there == true) return Screens.only(Screen.Home, Screen.Paired)
        if (at?.url != url && (shares.isNotEmpty() || serving)) pairAsk = c else pairNow(c)
        changed()
    }

    fun pairNow(c: Computer) {
        pairing = true
        Screens.only(Screen.Choose)
        connect(c)
    }

    fun connect(c: Computer, pin: String? = null) {
        if (c != chosen) choose(c)
        val mine = ++turn
        if (c.isPhone) return answered(c, ownServer, Gate.OPEN, null, null)
        asking = true
        changed()
        val (server, phone) = reach(c) to store.phone
        work.execute {
            val wrong = pin?.let(server::enter)
            var first = true
            do {
                var gate = if (wrong != null) Gate.ASKS_PIN else server.enter(phone, store.pin(c.url))
                val rules = if (gate == Gate.OPEN) server.rules() else null
                if (gate == Gate.OPEN && pin != null) store.keepPin(c.url, pin)
                if (rules?.pin == true && store.pin(c.url) == null) gate = Gate.ASKS_PIN // let in by an earlier version of the app, which didn't keep it
                val again = !first
                first = false
                main.post {
                    if (mine != turn) return@post
                    if (again && Screens.now != Screen.Choose) turn++ // the person went on without it
                    else answered(rules?.name?.ifBlank { null }?.let { Computer(it, c.url) } ?: c, server, gate, wrong, rules)
                }
                if (gate == Gate.WAITING || gate == Gate.UNREACHABLE) Thread.sleep(2500) // the Wi-Fi may need a moment, or the computer is just starting
            } while ((gate == Gate.WAITING || gate == Gate.UNREACHABLE && inFront) && mine == turn)
        }
    }

    private fun answered(c: Computer, now: Server, said: Gate, wrong: String?, theirs: Rules?, sure: Boolean = false) {
        if (chosen?.url == c.url) chosen = c
        gate = said
        pinError = wrong
        asking = false
        if (said != Gate.OPEN) {
            if (Screens.now != Screen.Choose) Screens.go(Screen.Choose) // its PIN is asked there
            return changed()
        }
        if (serving && !c.isPhone && !sure && store.ownPin.isNotEmpty() && theirs?.pin == false) {
            unsafe = c.name to { answered(c, now, said, null, theirs, true) }
            return changed()
        }
        handing = null
        rules = theirs
        if (at?.url != c.url || server == null) settle(c, null, now) else { computer = c; store.computer = c }
        if (pairing) Screens.only(Screen.Home, Screen.Paired) else if (Screens.now == Screen.Choose || Screens.now == Screen.HandOver) Screens.only(Screen.Home)
        pairing = false
        changed()
    }

    private fun reach(c: Computer) = if (c.isPhone) ownServer else Server(c.url, store, HomeSockets(app.getSystemService(ConnectivityManager::class.java)))

    /** From now on, `home` is the host, or `instead` for as long as that's away. Whoever is connected to this phone is told to come along. */
    private fun settle(home: Computer, instead: Computer?, to: Server) {
        val served = serving
        val url = (instead ?: home).takeIf { !it.isPhone }?.url
        computer = home
        store.computer = home
        standing = instead
        server = to
        there = null
        goneSince = SystemClock.elapsedRealtime()
        backTimes = 0
        places = null
        devices = emptyList()
        guests = emptyList()
        becoming = false
        if (served && url != null) work.execute { try { ownServer.moved(url) } catch (_: IOException) { /* it isn't running */ } }
        again()
        look()
        changed()
    }

    // ---- what goes on there ----

    private val beat = Runnable { look() }
    private var looking = false
    private var goneSince = 0L
    private var askedRules = 0L

    /** Every few seconds: what's new, and is the host still there? */
    fun look() {
        main.removeCallbacks(beat)
        if (!awake) return
        main.postDelayed(beat, if (inFront) 2500 else 4000)
        val to = server ?: return
        if (looking) return
        looking = true
        val (home, name) = (computer.takeIf { standing != null && it?.isPhone == false }) to store.phone
        val all = inFront
        work.execute {
            val now = try { to.news() } catch (e: IOException) { e }
            val news = now as? com.breysonlabs.lanshare.core.News
            val (shared, others) = if (news != null && all) try { to.places() to to.devices() } catch (_: IOException) { null to null } else null to null
            val waiting = if (own.running) ownServer.guests() else emptyList()
            val back = home != null && reach(home).enter(name, store.pin(home.url)) == Gate.OPEN
            main.post {
                looking = false
                if (to !== server) return@post look()
                guests = waiting
                if (news != null) {
                    there = true
                    goneSince = SystemClock.elapsedRealtime()
                    if (notes != news.notes) notes = news.notes
                    val next = news.next.filter(Finder::isHome)
                    if (standing == null && next != heirs) { heirs = next; store.heirs = next }
                } else if (now is Shut) {
                    if (Screens.now != Screen.Choose) connect(at!!) // it's being asked there already
                } else if (!serving || SystemClock.elapsedRealtime() - goneSince > 9000) {
                    there = false
                }
                if (shared != null) places = shared
                if (others != null) devices = others
                if (standing == null && !serving && there == true && SystemClock.elapsedRealtime() - askedRules > 30_000) { askedRules = SystemClock.elapsedRealtime(); refreshRules() }
                keepHost(back)
                changed()
            }
        }
    }

    /** Places that others share, without what comes from this phone. */
    val fromOthers get() = places?.filter { p -> !p.mine && shares.none { p.name == "${store.phone} · ${it.pick.title}" } } // an older LAN Share doesn't say whose they are

    fun device(d: Device) = d.id != myId && !(serving && d.id == 0L)

    /** What another device wants from this phone. */
    private fun heard(from: Server, m: Map<String, Any?>) {
        if (from !== server && !(becoming && m["type"] == "moved")) return
        when (m["type"]) {
            "offer" -> Transfers.offered(from, m)
            "answer" -> Transfers.answered(from, m)
            "pull" -> Transfers.pulled(from, m)
            "host" -> if (own.there && !serving) hostAsk = m["from"] as? String ?: return
            "hosting" -> (m["url"] as? String).let { url ->
                val name = handing ?: return
                if (url != null && Finder.isHome(url)) connect(Computer(name, url)) else { handing = null; notice = app.getString(R.string.declined_host, name) }
            }
            "moved" -> follow(m["url"] as? String ?: return)
        }
        changed()
    }

    // ---- being the host, and handing that over ----

    /** The other device that is asked to be the host, by name. */
    var handing: String? = null
        private set

    /** It has no PIN, while this phone has one: its name, and what to do on a yes. */
    var unsafe: Pair<String, () -> Unit>? = null

    fun stayHost() {
        unsafe = null
        handing = null
        turn++
        chosen = computer
        gate = Gate.OPEN
        changed()
    }

    /** Who asks this phone to be the host. */
    var hostAsk: String? = null
        private set

    /** This phone said yes, and its LAN Share has started, but the others are still at the old host. */
    private var becoming = false

    fun handOver(to: Device) {
        val (here, me) = (server ?: return) to (myId ?: return)
        handing = to.name
        changed()
        work.execute { try { here.askToHost(me, to) } catch (_: IOException) { false }.let { if (!it) main.post { handing = null; tell(app.getString(R.string.gone_device, to.name)) } } }
        main.postDelayed({ if (handing == to.name && !asking && gate != Gate.WAITING && Screens.now != Screen.Choose) { handing = null; tell(app.getString(R.string.declined_host, to.name)) } }, 60_000)
    }

    fun answerHost(yes: Boolean) {
        hostAsk = null
        val to = server ?: return
        becoming = yes
        changed()
        main.removeCallbacks(stopOwn)
        val (name, pin, like) = Triple(store.phone, store.ownPin, ownRules())
        work.execute {
            val up = yes && run { own.start(name); ownServer.setUp(pin, like) }
            try { to.answerHost(if (up) own.address() else null) } catch (_: IOException) { /* it's gone */ }
        }
        if (yes) main.postDelayed({ if (becoming) { becoming = false; if (!serving) own.stop() } }, 120_000) // the other one thought better of it
    }

    /** The host handed over to another device. */
    private fun follow(url: String) {
        if (!Finder.isHome(url) || url == at?.url) return
        if (own.mine(url)) return if (becoming) settle(thisPhone, null, ownServer) else Unit
        val home = computer ?: return
        if (url == home.url) return settle(home, null, reach(home))
        val (pin, name, temporary) = Triple(at?.url?.let(store::pin), store.phone, standing != null)
        work.execute {
            val to = reach(Computer("", url))
            val said = to.enter(name, pin)
            val theirs = if (said == Gate.OPEN) to.rules() else null
            if (said == Gate.OPEN && theirs?.pin == true && pin != null) store.keepPin(url, pin)
            main.post {
                val c = Computer(theirs?.name?.ifBlank { null } ?: url.removePrefix("http://"), url)
                if (said != Gate.OPEN) connect(c)
                else if (temporary) settle(home, c, to)
                else { rules = theirs; chosen = c; settle(c, null, to) }
            }
        }
    }

    private fun ownRules() = Rules(store.phone, store.ownPin.isNotEmpty(), store.ownApprove, store.ownTv)

    /** The PIN, approval or TV setting for when this phone is the host. */
    fun setOwn(change: Store.() -> Unit) {
        store.change()
        if (computer?.isPhone == true && own.running) { val (pin, like) = store.ownPin to ownRules(); work.execute { ownServer.setUp(pin, like) } }
        changed()
    }

    // ---- standing in for the computer ----

    /** Phones that can take over, in an order that all of them know. The computer itself named them while it was there. */
    private var heirs = emptyList<String>()
    private var backTimes = 0
    private var triedHeirs = 0L
    private val inOrder = compareBy<String> { url -> url.substringAfter("//").split('.', ':').fold(0L) { n, part -> n * 256 + (part.toLongOrNull() ?: 0) } }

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
                if (to !== server || standing != null) return@post
                if (theirs != null) rules = theirs
                else if (said != Gate.OPEN && said != Gate.UNREACHABLE) rules = null // it has a new PIN that this phone doesn't know
            }
        }
    }

    /** Goes back to the computer when it's there again. While it's away, the first phone in line takes over, and everyone else goes there. */
    private fun keepHost(back: Boolean) {
        val home = computer ?: return
        if (home.isPhone) return
        val now = SystemClock.elapsedRealtime()
        if (standing != null) {
            backTimes = if (back) backTimes + 1 else 0
            if (backTimes >= 2) return settle(home, null, reach(home))
        }
        val away = now - goneSince
        if (!standsIn && away < 9000 || now - triedHeirs < 5000) return // long enough for the computer to start LAN Share again, or to change to a new version
        triedHeirs = now
        val mine = own.address().takeIf { standsIn || shares.isNotEmpty() && canStandIn() }
        val line = (heirs + listOfNotNull(mine)).distinct().sortedWith(inOrder)
        val before = if (mine == null) line.filter { it != own.address() } else line.take(line.indexOf(mine))
        val (pin, name, was) = Triple(store.pin(home.url), store.phone, server)
        work.execute {
            val found = before.filter { it != standing?.url || there == true }.firstNotNullOfOrNull { url -> reach(Computer("", url)).takeIf { it.enter(name, pin) == Gate.OPEN } }
            val called = found?.rules()?.name.orEmpty().ifBlank { app.getString(R.string.another_phone) }
            main.post {
                if (server !== was || computer?.url != home.url) return@post
                if (found != null) { if (standing?.url != found.url) settle(home, Computer(called, found.url), found) }
                else if (mine != null && !standsIn && away >= 9000 + before.size * 6000L) settle(home, thisPhone, ownServer)
            }
        }
    }

    fun answer(guest: Guest, allow: Boolean) {
        guests = guests - guest
        changed()
        work.execute { ownServer.answer(guest, allow) }
    }

    // ---- connecting what this phone shares ----

    fun rename(name: String) {
        store.phone = name
        if (own.running) own.stop() // it says its name only when it starts
        again()
        changed()
    }

    /** Starts everything again: somewhere else, or because the phone has a new name. */
    fun again() {
        shares.forEach { it.share?.close(); it.share = null }
        presence?.close()
        presence = null
        place()
    }

    /** The others need a moment to hear where to go. */
    private val stopOwn = Runnable { if (!serving && !becoming) own.stop() }

    /** Connects what isn't connected yet, to the computer or to the server on this phone. That one runs only while it's needed. */
    private fun place() {
        if (!awake) return
        val to = server ?: return
        main.removeCallbacks(stopOwn)
        if (!serving) {
            if (own.running) main.postDelayed(stopOwn, 8000)
            return open(to, if (canStandIn()) own.address() else null)
        }
        val home = computer ?: return
        val (name, pin) = store.phone to if (standsIn) store.pin(home.url).orEmpty() else store.ownPin
        val like = rules.takeIf { standsIn } ?: ownRules()
        work.execute {
            own.start(name)
            val up = ownServer.setUp(pin, like)
            main.post {
                if (server !== to || !awake) return@post place()
                if (up) open(ownServer, home.url.takeIf { standsIn }) else notice = app.getString(R.string.not_started)
                look()
                changed()
            }
        }
    }

    private fun open(to: Server, next: String?) {
        shares.forEach { if (it.share == null) it.share = Share(to, store.phone, it.pick.title, it.files, next, ::changed) }
        if (presence == null) presence = Presence(to, store.phone, own.there, !store.accepts, ::changed) { m -> main.post { heard(to, m) } }
    }

    // ---- sharing ----

    fun share(pick: Pick) = share(pick.title, pick.folder, pick.uris.map(Uri::parse))

    fun share(name: String, folder: Boolean, uris: List<Uri>) {
        if (reading != null || uris.isEmpty()) return
        if (shares.any { it.pick.uris == uris.map(Uri::toString) }) return Screens.only(Screen.Sharing)
        reading = name
        changed()
        read(folder, uris) { read(name, uris, it) }
    }

    /** Looks up what's in there; null if it can't be opened. */
    fun read(folder: Boolean, uris: List<Uri>, done: (Found?) -> Unit) = work.execute {
        val found = try {
            val from = PhoneFiles(app.contentResolver)
            if (folder) from.folder(uris.single()) else from.files(uris) { app.resources.getQuantityString(R.plurals.files_count, it, count(it)) }
        } catch (_: IOException) {
            null
        }
        main.post { done(found) }
    }

    private fun read(name: String, uris: List<Uri>, found: Found?) {
        reading = null
        if (found == null) {
            notice = app.getString(R.string.gone, name.ifEmpty { app.getString(R.string.files) })
            remember(store.before.filter { it.uris != uris.map(Uri::toString) })
        } else if (found.files.isEmpty()) {
            notice = app.getString(R.string.nothing_inside, found.pick.title)
        } else if (computer != null) {
            shares = shares + Shared(found.pick, found.files)
            place()
            look()
            if (uris.size <= 50) remember(listOf(found.pick) + store.before.filter { it.uris != found.pick.uris }) // Android lets an app keep only so many files
            if (Screens.now == Screen.Pick || Screens.now == Screen.Sharing) Screens.only(Screen.Sharing)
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
        if (shares.isEmpty() && Screens.now == Screen.Sharing) Screens.only(Screen.Pick)
        changed()
    }

    /** From the notification. */
    fun stopAll() {
        shares.forEach(::stop)
        Transfers.stopAll()
        Player.close()
        resting = !inFront
        if (!awake) sleep()
        changed()
    }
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
