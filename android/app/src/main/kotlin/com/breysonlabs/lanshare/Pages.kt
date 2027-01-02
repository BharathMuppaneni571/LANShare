package com.breysonlabs.lanshare

import android.graphics.drawable.ClipDrawable
import android.graphics.drawable.LayerDrawable
import android.net.Uri
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ProgressBar
import com.breysonlabs.lanshare.core.Computer
import com.breysonlabs.lanshare.core.Finder
import com.breysonlabs.lanshare.core.Gate
import com.breysonlabs.lanshare.core.Guest
import com.breysonlabs.lanshare.core.Use

/** Rows that are made again only when there are others, so a list doesn't flicker or lose the finger on it. */
private class Rows<T>(val box: LinearLayout, private val make: (T) -> View) {
    private var now: List<T>? = null

    fun show(list: List<T>) {
        if (list == now) return
        now = list
        box.removeAllViews()
        list.forEach { box.addView(make(it)) }
    }
}

private fun iconFor(p: Pick) = when {
    p.folder -> R.drawable.ic_folder
    p.count > 1 -> R.drawable.ic_file
    p.type.startsWith("video/") -> R.drawable.ic_video
    p.type.startsWith("audio/") -> R.drawable.ic_audio
    p.type.startsWith("image/") -> R.drawable.ic_image
    else -> R.drawable.ic_file
}

/** Finds the computer, and gets let in. */
class ComputerPage(private val a: MainActivity) : Page() {
    private val look = a.look
    private val list = Rows<Pair<Computer, Boolean>>(look.column()) { (c, on) -> computer(c, on) }
    private val looking = look.text(a.getString(R.string.looking), 15, strong = true)
    private val note = look.text(a.getString(R.string.looking_note), 14, look.c.muted)
    private val pinNote = look.text("", 13, look.c.err, true)
    private val said = look.text("", 14, look.c.muted)
    private val pin = EditText(a).apply {
        inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD
        filters = arrayOf(InputFilter.LengthFilter(12))
        imeOptions = EditorInfo.IME_ACTION_DONE
        contentDescription = a.getString(R.string.pin)
        background = look.shape(look.c.surface, 99, look.c.active)
        textSize = 16f
        typeface = look.regular
        setTextColor(look.c.text)
        setOnEditorActionListener { _, _, _ -> connect(); true }
    }
    private val empty = with(look) { column(looking, note.top(6)).pad(18, 18).wide().apply { background = shape(c.card, 18) } }
    private val pinBox = with(look) {
        val field = row(pin.pad(20, 0).apply { layoutParams = LinearLayout.LayoutParams(0, dp(48), 1f) }, button(a.getString(R.string.ok), size = 14.5, height = 48) { connect() }.sides(10, 0))
        column(text(a.getString(R.string.asks_pin), 14.5, c.warn, true), field.wide().top(12), pinNote.top(10)).pad(18, 18).wide().top(16).apply { background = shape(c.warnBg, 18) }
    }

    override val body = with(look) {
        val address = item(tile(R.drawable.ic_globe, 42), text(a.getString(R.string.enter_address), 15.5), null, icon(R.drawable.ic_chevron, c.muted, 18))
            .pad(16, 11).wide().top(14).apply { background = shape(c.card, 18) }.tap(18, a.getString(R.string.enter_address)) { address() }
        column(title(a.getString(R.string.choose_title)), text(a.getString(R.string.choose_note), 14, c.muted).top(8), empty.top(18), list.box.wide().top(6), address, pinBox, said.top(18)).pad(0, 18, 16)
    }
    private val remembers = with(look) { text(a.getString(R.string.remembers), 13, c.muted).wide().apply { gravity = Gravity.CENTER } }
    private val go = look.button(a.getString(R.string.connect)) { connect() }
    override val foot = with(look) { column(remembers, go.wide().top(14)).pad(0, 10, 18) }

    private fun computer(c: Computer, on: Boolean): View = with(look) {
        val about = if (c.isPhone) a.getString(R.string.this_phone_note) else c.address
        item(tile(if (c.isPhone) R.drawable.ic_phone else R.drawable.ic_laptop, 42, true), text(c.name, 16, strong = true, lines = 1), text(about, 13.5, this.c.muted, lines = 1), if (on) icon(R.drawable.ic_check, this.c.accentText) else null)
            .pad(16, 16).wide().top(12)
            .apply { background = if (on) shape(this@with.c.soft, 18, this@with.c.accent, 2) else shape(this@with.c.card, 18); isSelected = on }
            .tap(18, "${c.name}, $about") { if (Hub.chosen != c) Hub.choose(c) }
    }

    private fun address() = a.ask(R.string.enter_address, R.string.address_note, "", a.getString(R.string.address_hint), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI, R.string.connect) { typed ->
        val url = Finder.readAddress(typed)
        if (url != null) Hub.connect(Hub.nearby.find { it.url == url } ?: Computer(Computer("", url).address.substringBefore(':'), url))
        if (url == null) a.getString(R.string.address_wrong) else null
    }

    private fun connect() {
        val c = Hub.chosen ?: return
        val typed = pin.text.toString()
        if (Hub.gate == Gate.ASKS_PIN && typed.isEmpty()) { pin.requestFocus(); return }
        Hub.connect(c, typed.ifEmpty { null }.takeIf { Hub.gate == Gate.ASKS_PIN })
        pin.setText("")
        a.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(pin.windowToken, 0)
    }

    override fun update() {
        val c = Hub.chosen
        val all = Hub.nearby + listOfNotNull(c?.takeIf { !it.isPhone && Hub.nearby.none { n -> n.url == it.url } }, Hub.thisPhone.takeIf { Hub.own.there })
        list.show(all.map { it to (it.url == c?.url) })
        list.box.shown = all.isNotEmpty()
        empty.shown = Hub.nearby.isEmpty() && (c == null || c.isPhone || Hub.gate == Gate.UNREACHABLE)
        val asks = Hub.gate == Gate.ASKS_PIN
        if (asks && !pinBox.shown) pin.post { pin.requestFocus() }
        pinBox.shown = asks
        pinNote.shown = Hub.pinError != null
        pinNote.say(Hub.pinError.orEmpty())
        val words = when {
            Hub.busy || c == null -> null
            Hub.gate == Gate.WAITING -> a.getString(R.string.waiting, c.name)
            Hub.gate == Gate.REFUSED -> a.getString(R.string.refused, c.name)
            Hub.gate == Gate.UNREACHABLE -> a.getString(R.string.unreachable, c.name)
            else -> null
        }
        said.shown = words != null
        said.say(words.orEmpty())
        said.setTextColor(if (Hub.gate == Gate.WAITING) look.c.warn else look.c.err)
        (go.getChildAt(0) as android.widget.TextView).say(a.getString(if (Hub.busy) R.string.connecting else R.string.connect))
        val can = c != null && !Hub.busy && Hub.gate != Gate.WAITING
        go.isEnabled = can
        go.alpha = if (can) 1f else .4f
    }
}

/** A folder, files, or something from last time. */
class PickPage(private val a: MainActivity) : Page() {
    private val look = a.look
    private val name = look.text("", 13.5, strong = true, lines = 1)
    private val reading = look.text("", 14, look.c.accentText, true)
    private val heading = look.text(a.getString(R.string.shared_before), 15.5, strong = true)
    private val list = Rows<Pick>(look.column(), ::before)

    override val body = with(look) {
        column(
            title(a.getString(R.string.pick_title)), text(a.getString(R.string.pick_note), 14, c.muted).top(8),
            big(R.drawable.ic_folder, R.string.a_folder, R.string.a_folder_note) { a.pick(true) }.top(20), big(R.drawable.ic_file, R.string.files, R.string.files_note) { a.pick(false) }.top(12),
            reading.top(18), heading.top(28), list.box.wide().top(6),
        ).pad(0, 18, 16)
    }
    override val foot = with(look) {
        val rename = text(a.getString(R.string.rename), 13.5, c.accentText, true).pad(12, 15).tap(99) { a.askName() }
        row(icon(R.drawable.ic_phone, c.muted), text(a.getString(R.string.shown_as), 13.5, c.muted).sides(8, 4), name.grow(), rename).pad(0, 8)
    }

    private fun big(icon: Int, name: Int, about: Int, does: () -> Unit) = with(look) {
        item(tile(icon, 52), text(a.getString(name), 17, strong = true), text(a.getString(about), 13.5, c.muted), icon(R.drawable.ic_chevron, c.muted))
            .pad(18, 24).wide().apply { background = shape(c.card, 20) }.tap(20, "${a.getString(name)}. ${a.getString(about)}", does)
    }

    private fun before(p: Pick): View = with(look) {
        val share = button(a.getString(R.string.share), false, size = 13.5, height = 40) { a.share(p.title, p.folder, p.uris.map(Uri::parse)) }
        share.contentDescription = "${a.getString(R.string.share)} ${p.title}"
        item(tile(iconFor(p)), text(p.title, 15.5, strong = true, lines = 1), text(a.about(p), 13, c.muted), share).pad(0, 11).wide()
    }

    override fun update() {
        name.say(Hub.store.phone)
        val busy = Hub.reading
        reading.shown = busy != null
        reading.say(a.getString(R.string.reading, busy?.ifEmpty { null } ?: a.getString(R.string.files)))
        val old = Hub.store.before.filter { p -> Hub.shares.none { it.pick.uris == p.uris } }
        heading.shown = old.isNotEmpty()
        list.show(old)
    }
}

/** What is shared, and who is using it right now. */
class SharingPage(private val a: MainActivity) : Page() {
    private class Live(val speed: android.widget.TextView, val share: android.widget.TextView, val bar: ProgressBar, var sent: Long)

    private val look = a.look
    private val title = look.title("")
    private val fine = look.text("", 14, strong = true)
    private val fineIcon = look.icon(R.drawable.ic_check, look.c.ok, 18)
    private val banner = with(look) { row(fineIcon, fine.grow().sides(10, 0)).pad(14, 13).wide() }
    private val address = look.text("", 17, look.c.accentText, true)
    private val instead = look.text("", 13.5, look.c.muted)
    private val open = with(look) {
        column(instead, address.top(6)).pad(18, 15).wide().top(10).apply { background = shape(c.soft, 18) }.tap(18) {
            val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, Hub.own.address())
            a.startActivity(android.content.Intent.createChooser(send, null))
        }
    }
    private val guests = Rows<Guest>(look.column(), ::guest)
    private val nobody = look.text(a.getString(R.string.nobody), 14, look.c.muted)
    private val live = HashMap<Use, Live>()
    private val things = Rows<Shared>(look.column(), ::thing)
    private val uses = Rows<Use>(look.column(), ::use)
    private var measured = 0L

    override val body = with(look) {
        column(title, banner.top(14), open, guests.box.wide(), things.box.wide().top(8), text(a.getString(R.string.right_now), 15.5, strong = true).top(28), nobody.top(10), uses.box.wide()).pad(0, 18, 16)
    }
    override val foot = with(look) { column(button(a.getString(R.string.share_more), icon = R.drawable.ic_plus) { Hub.screen = Screen.PICK; Hub.changed() }.wide()).pad(0, 10, 18) }

    private fun thing(s: Shared): View = with(look) {
        val stop = android.widget.FrameLayout(a).apply {
            addView(icon(R.drawable.ic_x, c.muted), android.widget.FrameLayout.LayoutParams(dp(20), dp(20), Gravity.CENTER))
            layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        }.tap(99, a.getString(R.string.stop_one, s.pick.title)) { Hub.stop(s) }
        item(tile(iconFor(s.pick)), text(s.pick.title, 15.5, strong = true, lines = 1), text(a.about(s.pick), 13, c.muted), stop).pad(14, 14).apply { setPaddingRelative(dp(14), dp(14), dp(6), dp(14)) }
            .wide().top(10).apply { background = shape(c.card, 18) }
    }

    private fun guest(g: Guest): View = with(look) {
        val no = button(a.getString(R.string.refuse), false, size = 14, height = 48) { Hub.answer(g, false) }
        val yes = button(a.getString(R.string.allow), size = 14, height = 48) { Hub.answer(g, true) }
        column(text(a.getString(R.string.wants_in, g.name), 14.5, c.warn, true), row(yes, no.sides(10, 0)).wide().top(12)).pad(18, 16).wide().top(10).apply { background = shape(c.warnBg, 18) }
    }

    private fun use(u: Use): View = with(look) {
        val name = u.path.substringAfterLast('/')
        val doing = a.getString(if (!u.plays) R.string.downloading else if (video(u)) R.string.watching else R.string.listening, name)
        val speed = text("", 13, c.muted)
        val share = text("", 13, c.muted)
        val bar = ProgressBar(a, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 1000
            progressDrawable = LayerDrawable(arrayOf(shape(c.strong, 99), ClipDrawable(shape(c.accent, 99), Gravity.START, ClipDrawable.HORIZONTAL))).apply {
                setId(0, android.R.id.background)
                setId(1, android.R.id.progress)
            }
            layoutParams = LinearLayout.LayoutParams(-1, dp(5))
        }
        live[u] = Live(speed, share, bar, u.sent)
        column(row(text(u.by, 15, strong = true, lines = 1).grow().sides(0, 10), speed).wide(), row(text(doing, 13, c.muted, lines = 1).grow().sides(0, 10), share).wide().top(5), bar.top(11)).pad(18, 15).wide().top(10)
            .apply { background = shape(c.surface, 18, c.strong) }
    }

    private fun video(u: Use) = Hub.shares.firstNotNullOfOrNull { it.files[u.path] }?.type?.startsWith("video/") == true

    override fun update() {
        val n = Hub.shares.size
        title.say(a.resources.getQuantityString(R.plurals.sharing_title, n, n))
        things.show(Hub.shares)
        val there = Hub.shares.any { it.connected } || Hub.gate != Gate.UNREACHABLE && Hub.busy
        fine.say(
            when {
                there -> a.getString(R.string.can_lock)
                Hub.serving -> a.getString(R.string.starting)
                else -> a.getString(R.string.reconnecting, Hub.computer?.name)
            },
        )
        fine.setTextColor(if (there) look.c.ok else look.c.warn)
        fineIcon.shown = there
        banner.background = look.shape(if (there) look.c.okSoft else look.c.warnBg, 14)

        open.shown = Hub.serving
        if (Hub.serving) {
            val at = Hub.own.address()
            instead.say(if (Hub.standsIn) a.getString(R.string.took_over, Hub.computer?.name) else a.getString(R.string.open_address))
            address.say(at ?: a.getString(R.string.no_wifi))
            open.isClickable = at != null
        }
        guests.show(Hub.guests)

        val now = Hub.shares.flatMap { it.share?.uses().orEmpty() }
        uses.show(now)
        nobody.shown = now.isEmpty()
        live.keys.retainAll(now.toSet())
        val at = android.os.SystemClock.elapsedRealtime()
        val seconds = (at - measured) / 1000f
        if (seconds < .9f) return // it changed in between; the speed needs a whole second
        measured = at
        for ((u, v) in live) {
            val sent = u.sent
            v.speed.say(a.getString(R.string.speed, a.size(((sent - v.sent) / seconds).toLong())))
            v.sent = sent
            v.share.say(java.text.NumberFormat.getPercentInstance().format(u.progress))
            v.bar.setProgress((u.progress * 1000).toInt(), true)
        }
    }
}
