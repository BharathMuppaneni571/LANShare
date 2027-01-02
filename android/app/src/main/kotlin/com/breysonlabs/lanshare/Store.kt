package com.breysonlabs.lanshare

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.provider.Settings
import com.breysonlabs.lanshare.core.Computer
import com.breysonlabs.lanshare.core.CookieShelf
import com.breysonlabs.lanshare.core.Json

/** Something that was picked: a folder, or one or more files. */
data class Pick(val title: String, val folder: Boolean, val uris: List<String>, val type: String, val count: Int, val size: Long)

/** A file that was downloaded or received, or a folder, which has no `uri`. */
data class Got(val name: String, val uri: String?, val type: String, val size: Long, val at: Long)

/** What the app remembers on this phone. */
class Store(context: Context) : CookieShelf {
    private val prefs: SharedPreferences = context.getSharedPreferences("lanshare", Context.MODE_PRIVATE)
    private val model = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.ifBlank { null } ?: Build.MODEL

    var phone: String
        get() = prefs.getString("phone", null) ?: model
        set(name) = put("phone", name.trim().take(40).ifEmpty { null })

    var computer: Computer?
        get() = prefs.getString("computer", null)?.let(Json::read)?.let { Computer(it["name"] as? String ?: return@let null, it["url"] as? String ?: return@let null) }
        set(c) = put("computer", c?.let { Json.write(mapOf("name" to it.name, "url" to it.url)) })

    /** The computer's PIN, for when this phone stands in for it: then it's asked for here too. */
    fun pin(url: String) = prefs.getString("pin $url", null)
    fun keepPin(url: String, pin: String) = put("pin $url", pin)

    /** For when this phone is the host itself. */
    var ownPin: String
        get() = prefs.getString("own pin", null).orEmpty()
        set(pin) = put("own pin", pin.ifEmpty { null })
    var ownApprove: Boolean
        get() = prefs.getBoolean("own approve", false)
        set(on) = prefs.edit().putBoolean("own approve", on).apply()
    var ownTv: Boolean
        get() = prefs.getBoolean("own tv", true)
        set(on) = prefs.edit().putBoolean("own tv", on).apply()

    /** Can others send files to this phone? */
    var accepts: Boolean
        get() = prefs.getBoolean("accepts", true)
        set(on) = prefs.edit().putBoolean("accepts", on).apply()

    /** Who takes over when the computer goes away, as it said last. */
    var heirs: List<String>
        get() = prefs.getString("heirs", null).orEmpty().lines().filter { it.isNotEmpty() }
        set(list) = put("heirs", list.joinToString("\n").ifEmpty { null })

    /** The newest note that was seen. */
    var seenNote: Long
        get() = prefs.getLong("seen note", 0)
        set(id) = prefs.edit().putLong("seen note", id).apply()

    /** Where a film was stopped, and how long it is, in seconds. The newest last. */
    private val stops: LinkedHashMap<String, Pair<Long, Long>> by lazy {
        prefs.getString("stops", null).orEmpty().lines().mapNotNull { line ->
            val m = Json.read(line) ?: return@mapNotNull null
            (m["file"] as? String ?: return@mapNotNull null) to ((m["at"] as? Long ?: 0) to (m["of"] as? Long ?: 0))
        }.toMap(LinkedHashMap())
    }

    fun stopped(file: String) = stops[file]
    fun keepStop(file: String, at: Long, of: Long) {
        stops.remove(file)
        if (at > 10 && at < of - 20) stops[file] = at to of // the titles at the end don't count
        while (stops.size > 200) stops.remove(stops.keys.first())
        put("stops", stops.entries.joinToString("\n") { (k, v) -> Json.write(mapOf("file" to k, "at" to v.first, "of" to v.second)) })
    }

    /** What came to this phone, the newest first. */
    var got: List<Got>
        get() = prefs.getString("got", null).orEmpty().lines().mapNotNull { line ->
            val m = Json.read(line) ?: return@mapNotNull null
            Got(m["name"] as? String ?: return@mapNotNull null, m["uri"] as? String, m["type"] as? String ?: "", m["size"] as? Long ?: 0, m["at"] as? Long ?: 0)
        }
        set(list) = put("got", list.take(50).joinToString("\n") { Json.write(mapOf("name" to it.name, "uri" to it.uri, "type" to it.type, "size" to it.size, "at" to it.at)) })

    /** What was shared before, the newest first. */
    var before: List<Pick>
        get() = prefs.getString("before", null).orEmpty().lines().mapNotNull(::read)
        set(list) = put("before", list.joinToString("\n") {
            Json.write(mapOf("title" to it.title, "folder" to it.folder, "uris" to it.uris.joinToString("\n"), "type" to it.type, "count" to it.count, "size" to it.size))
        })

    private fun read(line: String): Pick? {
        val m = Json.read(line) ?: return null
        return Pick(
            m["title"] as? String ?: return null, m["folder"] == true, (m["uris"] as? String ?: return null).lines(),
            m["type"] as? String ?: "", (m["count"] as? Long ?: 0).toInt(), m["size"] as? Long ?: 0,
        )
    }

    override fun load(host: String) =
        prefs.getString("cookies $host", null)?.let(Json::read).orEmpty().mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()

    override fun save(host: String, cookies: Map<String, String>) = put("cookies $host", Json.write(cookies))

    private fun put(key: String, value: String?) = prefs.edit().putString(key, value).apply()
}
