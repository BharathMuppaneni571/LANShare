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
