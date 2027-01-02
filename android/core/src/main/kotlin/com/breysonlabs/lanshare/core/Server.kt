package com.breysonlabs.lanshare.core

import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit
import javax.net.SocketFactory
import okhttp3.Call
import okhttp3.ConnectionPool
import okhttp3.ConnectionSpec
import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okio.BufferedSink

/** What the computer says when this phone wants to come in. */
enum class Gate { OPEN, ASKS_PIN, WAITING, REFUSED, UNREACHABLE }

/** How the computer is set up, so that this phone can do the same when it stands in for it. */
data class Rules(val name: String, val pin: Boolean, val approve: Boolean, val tv: Boolean)

/** A device that wants to come in. */
data class Guest(val key: String, val name: String)

/** Something that is shared: a folder on the computer, its router's drive, or what another device shares. */
data class Place(val id: String, val name: String, val kind: String, val mine: Boolean) {
    /** Others put their name before it: "Galaxy S25 · Trip". */
    val title get() = if (kind == "device") name.substringAfter(" · ") else name
    val by get() = if (kind == "device") name.substringBefore(" · ") else null
}

data class Entry(val name: String, val folder: Boolean, val size: Long)

/** A device that files can be sent to. `host`: it has the app, so it can also be the host. Number 0 is the computer itself. */
data class Device(val id: Long, val name: String, val kind: String, val host: Boolean)

data class Note(val id: Long, val from: String, val text: String, val at: Long)

/** The computer asks for a PIN or for a yes again. */
class Shut : IOException("not let in")

/** The computer doesn't want it, and says why. */
class Refused(why: String) : IOException(why)

/** What changes all the time. `next` is who takes over if this computer goes away. */
data class News(val notes: List<Note>, val next: List<String>)

/** Keeps the computer's cookies: they say that this phone was let in and knows the PIN. */
interface CookieShelf {
    fun load(host: String): Map<String, String>
    fun save(host: String, cookies: Map<String, String>)
}

/** The LAN Share that this phone is connected to. Its calls wait for the network, so never use them on the main thread. */
class Server(val url: String, private val shelf: CookieShelf, sockets: SocketFactory = SocketFactory.getDefault()) {
    private val jar = object : CookieJar {
        override fun loadForRequest(url: HttpUrl) =
            shelf.load(key(url)).map { (name, value) -> Cookie.Builder().name(name).value(value).hostOnlyDomain(url.host).build() }

        override fun saveFromResponse(url: HttpUrl, cookies: List<Cookie>) =
            shelf.save(key(url), shelf.load(key(url)) + cookies.associate { it.name to it.value })

        private fun key(url: HttpUrl) = "${url.host}:${url.port}"
    }

    /** For short questions. There is no https at home, and getting ready for it takes a slow phone a while. */
    private val quick = OkHttpClient.Builder().connectionSpecs(listOf(ConnectionSpec.CLEARTEXT)).socketFactory(sockets).cookieJar(jar).followRedirects(false).connectTimeout(4, TimeUnit.SECONDS).callTimeout(10, TimeUnit.SECONDS).build()

    /** For files: a paused film may stand still for hours. The ping notices when the Wi-Fi is gone. */
    internal val patient = quick.newBuilder().callTimeout(0, TimeUnit.SECONDS).readTimeout(0, TimeUnit.SECONDS).writeTimeout(0, TimeUnit.SECONDS)
        .pingInterval(8, TimeUnit.SECONDS).retryOnConnectionFailure(false)
        .connectionPool(ConnectionPool(0, 1, TimeUnit.SECONDS)).build() // after someone stops watching, the old connection is no good for the next file

    /** For reading files: a phone that shares them may need a while to wake up, but not longer. */
    private val reading = quick.newBuilder().callTimeout(0, TimeUnit.SECONDS).readTimeout(35, TimeUnit.SECONDS).build()

    /** After a while without the app, the Wi-Fi was off in between, and the old connections are dead without knowing it. */
    fun wake() = quick.connectionPool.evictAll()

    /** May this phone share? With "Approve new devices" on, this also asks the person at the computer. */
    fun knock(phone: String): Gate = try {
        ask(Request.Builder().url(url).head()).close() // gives a new phone its own key
        when (ask(Request.Builder().url("$url/api/shares")).use { it.code }) {
            200 -> Gate.OPEN
            401 -> Gate.ASKS_PIN
            423 -> when (post("/api/join", mapOf("name" to phone, "kind" to "phone")).use { it.body.string().trim('"') }) {
                "in" -> Gate.OPEN
                "wait" -> Gate.WAITING
                else -> Gate.REFUSED
            }
            else -> Gate.UNREACHABLE
        }
    } catch (_: IOException) {
        Gate.UNREACHABLE
    }

    /** The same with a PIN that this phone already knows. */
    fun enter(phone: String, pin: String?): Gate {
        val said = knock(phone)
        return if (said == Gate.ASKS_PIN && pin != null && enter(pin) == null) knock(phone) else said
    }

    /** Null when the PIN is right; otherwise what to tell the person. */
    fun enter(pin: String): String? = try {
        post("/api/login", mapOf("pin" to pin)).use { if (it.isSuccessful) null else it.body.string().ifBlank { "Wrong PIN" } }
    } catch (_: IOException) {
        "Couldn't reach the computer"
    }

    fun rules(): Rules? = settings()?.let { Rules(it["name"] as? String ?: "", it["pin"] == true, it["approve"] == true, it["tv"] == true) }

    /** Who waits to be let in. Only the machine that LAN Share runs on gets to know, and to answer. */
    fun guests(): List<Guest> = (settings()?.get("waiting") as? List<*>).orEmpty().mapNotNull { g ->
        (g as? Map<*, *>)?.let { Guest(it["key"] as? String ?: return@let null, it["name"] as? String ?: "") }
    }

    fun answer(guest: Guest, allow: Boolean) = try {
        post("/api/access", mapOf("key" to guest.key, "allow" to allow)).close()
    } catch (_: IOException) { // it asks again
    }

    /** For the server on this phone, which has just been started: waits until it's up, and sets it up. False if it doesn't come. */
    fun setUp(pin: String, rules: Rules): Boolean {
        repeat(40) {
            try {
                post("/api/settings", mapOf("pin" to pin, "approve" to rules.approve, "tv" to rules.tv, "inbox" to false)) // files sent to the phone would end up where nobody finds them
                    .use { if (it.isSuccessful) return true }
            } catch (_: IOException) { // not yet
            }
            Thread.sleep(200)
        }
        return false
    }

    // ---- what others share ----

    /** These wait for the network too, and throw an IOException when it doesn't work. */
    fun places(): List<Place> = Json.list(text("/api/shares")).mapNotNull { Place(it["id"] as? String ?: return@mapNotNull null, it["name"] as? String ?: "", it["kind"] as? String ?: "", it["mine"] == true) }

    fun list(place: Place, path: String) = entries(at("api", "list", place.id).addQueryParameter("path", path).build())
    fun search(place: Place, words: String) = entries(at("api", "search", place.id).addQueryParameter("q", words).build())
    private fun entries(url: HttpUrl) = Json.list(text(url)).map { Entry(it["name"] as? String ?: "", it["dir"] == true, it["size"] as? Long ?: 0) }

    fun file(place: Place, path: String) = at("f", place.id).apply { path.split('/').forEach(::addPathSegment) }.build()

    /** A small picture of a photo or a film, as a JPEG. Null if the computer can't make one. */
    fun thumb(place: Place, path: String): ByteArray? = try {
        reading.newCall(Request.Builder().url(at("thumb", place.id).apply { path.split('/').forEach(::addPathSegment) }.build()).build()).execute().use { if (it.code == 200) it.body.bytes() else null }
    } catch (_: IOException) {
        null
    }

    fun read(url: HttpUrl, from: Long): InputStream {
        val call = reading.newCall(Request.Builder().url(url).apply { if (from > 0) header("Range", "bytes=$from-") }.build())
        val r = call.execute()
        if (!r.isSuccessful) { r.close(); throw refusal(r.code) }
        val rest = Rest(r.body.byteStream(), call::cancel)
        if (from > 0 && r.code != 206) try { rest.from(from) } catch (e: IOException) { rest.close(); throw e }
        return rest
    }

    // ---- notes ----

    fun news(): News {
        val m = Json.read(text("/api/text")) ?: throw IOException("that isn't LAN Share")
        return News(
            (m["texts"] as? List<*>).orEmpty().mapNotNull { n -> (n as? Map<*, *>)?.let { Note(it["id"] as? Long ?: 0, it["from"] as? String ?: "", it["text"] as? String ?: "", it["at"] as? Long ?: 0) } },
            (m["next"] as? List<*>).orEmpty().filterIsInstance<String>(),
        )
    }

    fun note(from: String, text: String) = sent(post("/api/text", mapOf("from" to from, "text" to text)))
    fun forgetNotes() = sent(ask(Request.Builder().url("$url/api/text").delete()))

    // ---- sending to another device: it's asked first, and then gets the files one by one ----

    fun devices(): List<Device> = Json.list(text("/api/devices")).filter { it["hidden"] != true }
        .map { Device(it["id"] as? Long ?: 0, it["name"] as? String ?: "", it["kind"] as? String ?: "", it["host"] == true) }

    /** Gives the offer's number. */
    fun offer(from: Long, to: Device, files: List<Pair<String, Source>>): String =
        post("/api/send", mapOf("from" to from, "to" to to.id, "files" to files.map { (name, f) -> mapOf("name" to name, "size" to f.size) })).use { if (it.isSuccessful) Json.read(it.body.string())?.get("id") as? String else null }
            ?: throw IOException("${to.name} isn't there any more")

    fun accept(offer: String, yes: Boolean) = sent(post("/api/send/$offer/answer", mapOf("accept" to yes)))

    /** A file from an offer, which the other device sends from its start each time. */
    fun offered(offer: String, index: Int, size: Long, type: String) = object : Source {
        override val size = size
        override val type = type
        override fun open(from: Long) = read(at("api", "send", offer, "$index").build(), 0).from(from)
    }

    /** The other device wants a file now. */
    fun hand(token: String, file: Source, moved: (Int, Long) -> Unit) = give("POST", at("relay", token).build(), file, 0, file.size, moved)

    /** Files for the computer itself go straight to its Downloads, and carry on where they stopped. Null once all of it is there. */
    fun toComputer(from: String, name: String, file: Source, moved: (Int, Long) -> Unit): Call? {
        val m = post("/api/resume", mapOf("to" to "inbox", "path" to name, "size" to file.size, "print" to "app", "from" to from)).use { if (it.isSuccessful) Json.read(it.body.string()) else throw Refused(it.body.string()) }
        val have = m?.get("have") as? Long ?: 0
        return give("PUT", at("api", "resume", m?.get("id") as? String ?: return null).addQueryParameter("at", "$have").build(), file, have, file.size, moved)
    }

    /** A request that carries a part of a file. */
    internal fun give(method: String, url: HttpUrl, file: Source, from: Long, to: Long, moved: (Int, Long) -> Unit): Call {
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
                    moved(n, at)
                }
            }
        }
        return patient.newCall(Request.Builder().url(url).method(method, body).build())
    }

    // ---- being the host ----

    /** Asks another phone with the app to be the host from now on. Only this phone's own server takes it. */
    fun askToHost(from: Long, to: Device) = sent(post("/api/host", mapOf("from" to from, "to" to to.id)))
    fun answerHost(url: String?) = sent(post("/api/host/answer", mapOf("url" to url)))

    /** Tells every open page and app that the host is somewhere else now. */
    fun moved(to: String) = sent(post("/api/moved", mapOf("url" to to)))

    private fun settings() = try {
        ask(Request.Builder().url("$url/api/settings")).use { if (it.isSuccessful) Json.read(it.body.string()) else null }
    } catch (_: IOException) {
        null
    }

    internal fun at(vararg path: String): HttpUrl.Builder = url.toHttpUrl().newBuilder().apply { path.forEach(::addPathSegment) }

    private fun text(url: HttpUrl) = ask(Request.Builder().url(url)).use { if (it.isSuccessful) it.body.string() else throw refusal(it.code) }
    private fun text(path: String) = text((url + path).toHttpUrl())
    private fun refusal(code: Int) = when (code) { 404 -> Gone(); 401, 423 -> Shut(); else -> IOException("the computer said $code") }
    private fun sent(r: okhttp3.Response) = r.use { it.isSuccessful }

    private fun ask(r: Request.Builder) = quick.newCall(r.build()).execute()

    private fun post(path: String, values: Map<String, Any?>) = ask(Request.Builder().url(url + path).post(Json.write(values).toRequestBody("application/json".toMediaType())))
}
