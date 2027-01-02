package com.breysonlabs.lanshare

import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ProgressBar
import android.widget.TextView
import com.breysonlabs.lanshare.core.Device
import com.breysonlabs.lanshare.core.Entry
import com.breysonlabs.lanshare.core.Gone
import com.breysonlabs.lanshare.core.Place
import java.io.IOException
import java.util.Locale

fun clock(seconds: Long): String = if (seconds < 3600) "%d:%02d".format(Locale.getDefault(), seconds / 60, seconds % 60) else "%d:%02d:%02d".format(Locale.getDefault(), seconds / 3600, seconds / 60 % 60, seconds % 60)

/** The rows of a folder are used again and again while it scrolls, because there can be thousands of files in one. */
class FolderPage(private val a: MainActivity, private val place: Place, private val path: String) : Page() {
    private enum class Kind(val label: Int, val type: String?) { ALL(R.string.all, null), VIDEOS(R.string.videos, "video/"), MUSIC(R.string.music, "audio/"), PHOTOS(R.string.photos, "image/"), OTHER(R.string.other, "") }

    private val look = a.look
    override val tab = Screen.Home
    override val scrolls = false
    private val about = look.text("", 12.5, look.c.muted, lines = 1)
    private val name = path.substringAfterLast('/').ifEmpty { place.title }
    override val head = a.header(name, about, look.press(R.drawable.ic_download, a.getString(R.string.download_all, name), look.c.text, 22) {
        a.confirm(a.getString(R.string.download_all_ask, name), R.string.download) { a.allowSaving { Transfers.downloadFolder(place, path); Screens.go(Screen.Downloads) } }
    })

    /** Names in here, or paths from the share's start when they were searched for. */
    private var all: List<Entry>? = null
    private var found = false
    private var sifted = emptyList<Entry>()
    private var kind = Kind.ALL
    private var trouble: String? = null
    private var turn = 0

    private val words = look.field(a.getString(R.string.search_in, name), InputType.TYPE_CLASS_TEXT).apply {
        isSingleLine = true
        imeOptions = EditorInfo.IME_ACTION_SEARCH
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: Editable?) {
                removeCallbacks(load)
                postDelayed(load, if (s.isNullOrBlank()) 0 else 350)
            }
        })
    }
    private val load: Runnable = Runnable { load() }
    private val chips = look.row()
    private val message = look.text("", 14, look.c.muted).apply { gravity = Gravity.CENTER }
    private val again = look.button(a.getString(R.string.try_again), false, size = 14, height = 46) { load() }

    private val rows = object : BaseAdapter() {
        override fun getCount() = sifted.size
        override fun getItem(position: Int) = sifted[position]
        override fun getItemId(position: Int) = position.toLong()
        override fun getView(position: Int, old: View?, parent: ViewGroup) = ((old?.tag as? Row) ?: Row()).also { it.show(sifted[position]) }.view
    }
    private val list = ListView(a).apply {
        divider = null
        selector = android.graphics.drawable.ColorDrawable(0)
        isVerticalScrollBarEnabled = false
        isFastScrollEnabled = true
        adapter = rows
        setOnItemClickListener { _, _, i, _ -> open(sifted[i]) }
    }

    override val body = with(look) {
        val search = row(icon(R.drawable.ic_search, c.muted, 18), words.apply { layoutParams = LinearLayout.LayoutParams(0, -2, 1f) }.sides(10, 0)).pad(16, 0).wide().apply { background = shape(c.card, 99) }
        val middle = FrameLayout(a).apply {
            addView(list)
            addView(column(message, again.top(14)).apply { gravity = Gravity.CENTER }.pad(20, 20), FrameLayout.LayoutParams(-1, -1))
            layoutParams = LinearLayout.LayoutParams(-1, 0, 1f)
        }
        column(search.top(6), HorizontalScrollView(a).apply { isHorizontalScrollBarEnabled = false; addView(chips) }.wide().top(12), middle.top(8))
    }

    init {
        chips()
        load()
    }

    private fun chips(): Unit = with(look) {
        chips.removeAllViews()
        for (k in Kind.entries) {
            val on = k == kind
            val chip = text(a.getString(k.label), 13, if (on) c.onInk else c.text, on).pad(13, 11).sides(0, 7).apply { background = shape(if (on) c.ink else c.card, 99); isSelected = on }
            chips.addView(chip.tap(99, a.getString(k.label)) { kind = k; chips(); sift() })
        }
    }

    private fun load() {
        val mine = ++turn
        val (server, text) = (Hub.server ?: return) to words.text.toString().trim()
        trouble = null
        say()
        Hub.work.execute {
            var wrong: String? = null
            val got = try {
                val here = if (server.places().any { it.id == place.id && it.name == place.name }) place else server.places().find { it.name == place.name } ?: throw Gone()
                if (text.isEmpty()) server.list(here, path) else try {
                    server.search(here, text).filter { path.isEmpty() || it.name.startsWith("$path/") }
                } catch (_: Gone) { // a router's drive can't be searched, so look only at what's in here
                    server.list(here, path).filter { it.name.contains(text, true) }.map { if (path.isEmpty()) it else Entry("$path/${it.name}", it.folder, it.size) }
                }
            } catch (e: IOException) {
                wrong = a.getString(if (e is Gone) R.string.not_shared_now else R.string.not_loaded)
                null
            }
            Hub.main.post {
                if (mine != turn) return@post
                trouble = wrong
                if (got != null || all == null) { all = got; found = text.isNotEmpty() }
                sift()
            }
        }
    }

    private fun sift() {
        val types = Kind.entries.mapNotNull { it.type }.filter { it.isNotEmpty() }
        sifted = all.orEmpty().filter { e ->
            e.folder && !found || when (val t = kind.type) {
                null -> true
                "" -> types.none { typeOf(e.name).startsWith(it) }
                else -> typeOf(e.name).startsWith(t)
            }
        }
        rows.notifyDataSetChanged()
        say()
    }

    private fun say() {
        val n = all?.count { !it.folder } ?: 0
        val where = place.by?.let { a.getString(R.string.from, it) } ?: a.getString(R.string.on, Hub.at?.name)
        about.say(if (all == null || n == 0) where else "$where · ${a.resources.getQuantityString(R.plurals.files_count, n, count(n))}")
        val text = trouble ?: if (all == null) a.getString(R.string.looking_up) else if (sifted.isEmpty()) a.getString(if (found) R.string.nothing_found else R.string.empty_here) else null
        message.shown = text != null
        again.shown = trouble != null
        list.shown = text == null
        message.say(text.orEmpty())
    }

    private fun pathOf(e: Entry) = if (found || path.isEmpty()) e.name else "$path/${e.name}"
    private fun itemOf(e: Entry) = Item(place, pathOf(e), e.size)

    private fun open(e: Entry) {
        if (e.folder) return Screens.go(Screen.Folder(place, pathOf(e)))
        val it = itemOf(e)
        if (!it.film && !it.song && !it.photo) return Lent.open(a, it)
        val same = sifted.filter { o -> !o.folder && typeOf(o.name).substringBefore('/') == it.type.substringBefore('/') }
        val list = same.map(::itemOf)
        Player.open(list, list[same.indexOf(e)])
        Screens.go(Screen.Play)
    }

    private inner class Row {
        private val picture = ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER_CROP; clipToOutline = true }
        private val icon = look.icon(R.drawable.ic_file, look.c.accentText, 21)
        private val tile = FrameLayout(a).apply {
            background = look.shape(look.c.soft, 12)
            clipToOutline = true
            addView(icon, FrameLayout.LayoutParams(look.dp(21), look.dp(21), Gravity.CENTER))
            addView(picture, FrameLayout.LayoutParams(-1, -1))
            layoutParams = LinearLayout.LayoutParams(look.dp(46), look.dp(46))
        }
        private val name = look.text("", 15.5, strong = true, lines = 1)
        private val note = look.text("", 13, look.c.muted, lines = 1)
        private val bar = look.bar(4).apply { layoutParams = LinearLayout.LayoutParams(look.dp(120), look.dp(4)) }
        private var entry: Entry? = null
        private val go = look.icon(R.drawable.ic_chevron, look.c.muted)
        private val save = look.press(R.drawable.ic_download, a.getString(R.string.download)) { entry?.let { e -> a.allowSaving { Transfers.download(place, pathOf(e), e.size); Hub.tell(a.getString(R.string.downloading, e.name.substringAfterLast('/'))) } } }.apply { isFocusable = false }
        val view: View = with(look) { item(tile, name, column(note, bar.top(5)), row(go, save)).apply { setPaddingRelative(0, dp(10), 0, dp(10)); tag = this@Row } }

        fun show(e: Entry) {
            entry = e
            val it = itemOf(e)
            name.say(e.name.substringAfterLast('/'))
            val stop = if (it.film) Hub.store.stopped(it.key) else null
            note.say(
                when {
                    e.folder -> a.getString(R.string.folder)
                    stop != null -> "${a.size(e.size)} · ${a.getString(R.string.stopped_at, clock(stop.first))}"
                    found && '/' in e.name -> "${a.size(e.size)} · ${e.name.substringBeforeLast('/')}"
                    else -> a.size(e.size)
                },
            )
            bar.shown = stop != null
            if (stop != null) bar.progress = (stop.first * 1000 / stop.second.coerceAtLeast(1)).toInt()
            go.shown = e.folder
            save.shown = !e.folder
            save.contentDescription = "${a.getString(R.string.download)} ${name.text}"
            icon.setImageResource(if (e.folder) R.drawable.ic_folder else iconFor(it.type))
            picture.setImageDrawable(null)
            picture.shown = false
            if (e.folder) Pictures.nothing(picture) else Pictures.small(it, picture) { picture.shown = true }
        }
    }

    private var server: Any? = Hub.server
    override fun update() {
        if (trouble != null && Hub.there == true && Hub.server !== server) { server = Hub.server; load() } // the host changed, and may have it again
    }

    /** What was watched meanwhile shows where it was stopped. */
    override fun shown() = rows.notifyDataSetChanged()
}

/** What comes to this phone, and what has come. */
class DownloadsPage(private val a: MainActivity) : Page() {
    private class Live(val note: TextView, val bar: ProgressBar, val meter: Meter)

    private val look = a.look
    override val tab = Screen.Home
    override val head = a.header(a.getString(R.string.downloads), look.text(a.getString(R.string.saved_where), 12.5, look.c.muted, lines = 1))
    private val live = HashMap<Getting, Live>()
    private val coming = Rows<Getting>(look.column(), ::one)
    private val done = Rows<Got>(look.column(), ::got)
    private val heading = look.text(a.getString(R.string.done), 15.5, strong = true)
    private val empty = look.text(a.getString(R.string.no_downloads), 14, look.c.muted)
    override val body = with(look) { column(empty.top(10), coming.box.wide(), heading.top(24), done.box.wide().top(2), text(a.getString(R.string.goes_on), 13, c.accentText, true).wide().top(16).pad(12, 14).apply { gravity = Gravity.CENTER; background = shape(c.soft, 14) }).pad(0, 0, 18) }

    private fun one(g: Getting): View = with(look) {
        val note = text("", 13, c.muted, lines = 1)
        val bar = bar()
        live[g] = Live(note, bar, Meter())
        val stop = press(R.drawable.ic_x, a.getString(R.string.stop_one_download, g.title)) { Transfers.stop(g) }
        column(item(tile(if (g.folder) R.drawable.ic_folder else iconFor(g.type)), text(g.title, 15, strong = true, lines = 1), note, stop).wide(), bar.top(12)).wide().top(12)
            .apply { background = shape(c.surface, 18, c.strong); setPaddingRelative(dp(16), dp(14), dp(8), dp(16)) }
    }

    private fun got(g: Got): View = with(look) {
        val about = "${a.size(g.size)} · ${a.ago(g.at)}"
        item(tile(if (g.uri == null) R.drawable.ic_folder else iconFor(g.type)), text(g.name, 15.5, strong = true, lines = 1), text(about, 13, c.muted), icon(R.drawable.ic_open, c.muted)).pad(0, 11).wide().tap(12, "${a.getString(R.string.open)} ${g.name}") {
            if (g.uri != null) Lent.view(a, Uri.parse(g.uri), g.type) else try { a.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)) } catch (_: ActivityNotFoundException) { Hub.tell(a.getString(R.string.no_app)) }
        }
    }

    override fun update() {
        val now = Transfers.getting
        coming.show(now)
        live.keys.retainAll(now.toSet())
        for ((g, v) in live) {
            val at = g.done.get()
            val files = if (g.files > 1) a.getString(R.string.of_files, count(g.ready), a.resources.getQuantityString(R.plurals.files_count, g.files, count(g.files))) else a.getString(R.string.of, a.size(at), a.size(g.size))
            val speed = v.meter.perSecond(at)
            v.note.say(
                when (g.state) {
                    State.WAITING -> a.getString(R.string.waits)
                    State.FAILED -> a.getString(R.string.failed)
                    else -> if (speed > 0) "$files · ${a.getString(R.string.speed, a.size(speed))}" else files
                },
            )
            v.note.setTextColor(if (g.state == State.FAILED) look.c.err else look.c.muted)
            v.bar.setProgress(if (g.size == 0L) 0 else (at * 1000 / g.size).toInt(), true)
        }
        done.show(Hub.store.got)
        heading.shown = Hub.store.got.isNotEmpty()
        empty.shown = now.isEmpty() && Hub.store.got.isEmpty()
    }
}

/** Files for one other device. */
class SendPage(private val a: MainActivity, private val to: Device) : Page() {
    private class Live(val note: TextView, val bar: ProgressBar, val meter: Meter)

    private val look = a.look
    override val head = a.header(a.getString(R.string.send_to, to.name), look.text(a.getString(if (to.id == 0L) R.string.send_note_computer else R.string.send_note), 12.5, look.c.muted, lines = 1))
    private val live = HashMap<Sending, Live>()
    private val list = Rows<Sending>(look.column(), ::one)
    private val empty = look.text(a.getString(R.string.pick_to_send), 14, look.c.muted)
    override val body = with(look) { column(empty.top(10), list.box.wide()).pad(0, 0, 16) }
    override val foot = with(look) { column(button(a.getString(R.string.add_files), icon = R.drawable.ic_plus) { a.pickFor(to) }.wide()).pad(0, 10, 18) }

    private fun one(s: Sending): View = with(look) {
        val note = text("", 13, c.muted, lines = 1)
        val bar = bar()
        live[s] = Live(note, bar, Meter())
        val title = if (s.files.size == 1) s.files[0].first else a.resources.getQuantityString(R.plurals.files_count, s.files.size, count(s.files.size))
        val names = s.files.take(4).map { (name, f) -> row(icon(iconFor(f.type), c.accentText, 18), text(name, 14, lines = 1).grow().sides(12, 12), text(a.size(f.size), 13, c.muted)).pad(0, 7).wide() }
        val more = if (s.files.size > 4) listOf(text(a.getString(R.string.and_more, count(s.files.size - 4)), 13, c.muted).top(6)) else emptyList()
        column(
            row(column(text(title, 15.5, strong = true, lines = 1), note.top(4)).grow(), press(R.drawable.ic_x, a.getString(R.string.stop)) { Transfers.stop(s) }).wide(),
            *(if (s.files.size > 1) listOf(column(*(names + more).toTypedArray()).wide().top(8)) else emptyList()).toTypedArray(), bar.top(12),
        ).wide().top(12).apply { background = shape(c.surface, 18, c.strong); setPaddingRelative(dp(18), dp(12), dp(12), dp(18)) }
    }

    override fun update() {
        val now = Transfers.sending.filter { it.to.id == to.id && it.to.name == to.name }
        list.show(now)
        empty.shown = now.isEmpty()
        live.keys.retainAll(now.toSet())
        for ((s, v) in live) {
            val at = if (s.state == State.DONE) s.size else s.sent.values.sum()
            val speed = v.meter.perSecond(at)
            v.note.say(
                when (s.state) {
                    State.ASKED -> a.getString(R.string.waits_for_yes, to.name)
                    State.DECLINED -> a.getString(R.string.declined, to.name)
                    State.FAILED -> a.getString(R.string.failed)
                    State.DONE -> "${a.getString(R.string.sent)} · ${a.size(s.size)}"
                    else -> "${a.getString(R.string.of, a.size(at), a.size(s.size))} · ${a.getString(R.string.speed, a.size(speed))}"
                },
            )
            v.note.setTextColor(when (s.state) { State.DONE -> look.c.ok; State.FAILED, State.DECLINED -> look.c.err; else -> look.c.muted })
            v.bar.setProgress(if (s.size == 0L) 1000 else (at * 1000 / s.size).toInt(), true)
        }
    }
}
