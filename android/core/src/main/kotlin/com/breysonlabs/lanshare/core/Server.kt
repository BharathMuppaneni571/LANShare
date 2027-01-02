package com.breysonlabs.lanshare.core

import java.io.IOException
import java.util.concurrent.TimeUnit
import javax.net.SocketFactory
import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/** What the computer says when this phone wants to come in. */
enum class Gate { OPEN, ASKS_PIN, WAITING, REFUSED, UNREACHABLE }

/** How the computer is set up, so that this phone can do the same when it stands in for it. */
data class Rules(val name: String, val pin: Boolean, val approve: Boolean, val tv: Boolean)

/** A device that wants to come in. */
data class Guest(val key: String, val name: String)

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

    /** For short questions. */
    private val quick = OkHttpClient.Builder().socketFactory(sockets).cookieJar(jar).followRedirects(false).connectTimeout(4, TimeUnit.SECONDS).callTimeout(10, TimeUnit.SECONDS).build()

    /** For files: a paused film may stand still for hours. The ping notices when the Wi-Fi is gone. */
    internal val patient = quick.newBuilder().callTimeout(0, TimeUnit.SECONDS).readTimeout(0, TimeUnit.SECONDS).writeTimeout(0, TimeUnit.SECONDS)
        .pingInterval(8, TimeUnit.SECONDS).retryOnConnectionFailure(false).build()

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

    private fun settings() = try {
        ask(Request.Builder().url("$url/api/settings")).use { if (it.isSuccessful) Json.read(it.body.string()) else null }
    } catch (_: IOException) {
        null
    }

    private fun ask(r: Request.Builder) = quick.newCall(r.build()).execute()

    private fun post(path: String, values: Map<String, Any?>) = ask(Request.Builder().url(url + path).post(Json.write(values).toRequestBody("application/json".toMediaType())))
}
