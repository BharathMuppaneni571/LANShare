package com.breysonlabs.lanshare

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.net.Uri
import android.os.Build
import android.text.InputFilter
import android.text.InputType
import android.text.format.DateUtils
import android.view.Gravity
import android.view.View
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.Switch
import com.breysonlabs.lanshare.core.Computer
import com.breysonlabs.lanshare.core.Device
import com.breysonlabs.lanshare.core.Note
import com.breysonlabs.lanshare.core.Place

fun iconFor(d: Device) = if (d.kind == "phone") R.drawable.ic_phone else R.drawable.ic_laptop
fun MainActivity.ago(at: Long): CharSequence =
    if (System.currentTimeMillis() - at < 60_000) getString(R.string.just_now) else DateUtils.getRelativeTimeSpanString(at, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE)

/** Who is here, and what they share. */
class HomePage(private val a: MainActivity) : Page() {
    private val look = a.look
    override val tab = Screen.Home

    private val goneText = look.text("", 14, look.c.muted)
    private val goneTitle = look.text("", 14.5, look.c.warn, true)
    private val instead = look.button(a.getString(R.string.use_this_phone), size = 14, height = 46) { Hub.connect(Hub.thisPhone) }
    private val gone = with(look) {
        val other = button(a.getString(R.string.choose_other), false, size = 14, height = 46) { Screens.go(Screen.Choose) }
        column(goneTitle, goneText.top(6), row(instead, other.sides(10, 0)).top(12)).pad(18, 16).wide().top(10).apply { background = shape(c.warnBg, 18) }
    }
    private val hostText = look.text("", 13.5, look.c.muted)
    private val hostAt = look.text("", 16, look.c.accentText, true)
    private val host = with(look) {
        column(hostText, hostAt.top(5)).pad(18, 14).wide().top(10).apply { background = shape(c.soft, 18) }.tap(18) {
            val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, Hub.own.address())
            a.startActivity(Intent.createChooser(send, null))
        }
    }
    private val guests = guests(a)
    private val devices = Rows<Device>(look.row()) { d ->
        with(look) {
            val about = a.getString(if (d.kind == "phone") R.string.phone else R.string.computer)
            column(tile(iconFor(d), 40, true), text(d.name, 13.5, strong = true, lines = 1).top(11), text(about, 12, c.muted, lines = 1).top(4)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                background = shape(c.card, 18)
                pad(8, 14, 12)
                layoutParams = LinearLayout.LayoutParams(dp(106), -2)
            }.sides(0, 12).tap(18, a.getString(R.string.send_to, d.name)) { Screens.go(Screen.Send(d)); a.pickFor(d) }
        }
    }
    private val swipe = HorizontalScrollView(a).apply { isHorizontalScrollBarEnabled = false; addView(devices.box) }
    private val alone = look.text(a.getString(R.string.nobody_here), 13.5, look.c.muted)
    private val places = Rows<Place>(look.column()) { p ->
        with(look) {
            val by = p.by
            val about = if (by != null) a.getString(R.string.from, by) else a.getString(R.string.on, Hub.at?.name)
            val icon = when {
                p.kind == "ftp" -> tile(R.drawable.ic_folder)
                by == null -> tile(R.drawable.ic_folder)
                else -> tile(Hub.devices.find { it.name == by }?.let(::iconFor) ?: R.drawable.ic_phone, computer = true)
            }
            item(icon, text(p.title, 15.5, strong = true, lines = 1), text(about, 13, c.muted, lines = 1), icon(R.drawable.ic_chevron, c.muted))
                .pad(0, 11).wide().tap(12, "${p.title}, $about") { Screens.go(Screen.Folder(p, "")) }
        }
    }
    private val nothing = look.text("", 13.5, look.c.muted)
    private val youWhat = look.text("", 15, strong = true, lines = 1)
    private val youWho = look.text("", 12.5, look.c.ok, lines = 1)
    private val loadWhat = look.text("", 15, strong = true, lines = 1)
    private val loadHow = look.text("", 12.5, look.c.muted, lines = 1)
    private val song = look.text("", 14.5, strong = true, lines = 1)
    private val songButton = look.press(R.drawable.ic_pause, a.getString(R.string.pause), look.c.text) { Player.toggle() }
    private val songRow = with(look) {
        row(icon(R.drawable.ic_audio, c.accentText), song.grow().sides(12, 4), songButton, press(R.drawable.ic_x, a.getString(R.string.stop)) { Player.close() }).wide().top(18)
            .apply { background = shape(c.card, 18); setPaddingRelative(dp(18), dp(3), dp(4), dp(3)) }.tap(18) { Screens.go(Screen.Play) }
    }

    override val body = with(look) {
        fun half(icon: Int, name: Int, what: View, how: View, color: Int, back: Int, does: () -> Unit) =
            column(row(icon(icon, color, 16), text(a.getString(name), 13, color, true).sides(8, 0)), what.top(9), how.top(4)).pad(16, 15).grow().apply { background = shape(back, 18) }.tap(18, null, does)
        val you = half(R.drawable.ic_upload, R.string.you_share, youWhat, youWho, c.ok, c.okSoft) { Screens.tab(Screen.Pick) }
        val load = half(R.drawable.ic_download, R.string.downloads, loadWhat, loadHow, c.accentText, c.card) { Screens.go(Screen.Downloads) }
        column(
            gone, host, guests.box.wide(),
            row(text(a.getString(R.string.nearby), 15.5, strong = true).grow(), text(a.getString(R.string.tap_to_send), 12.5, c.muted)).wide().top(12), swipe.wide().top(12), alone.top(10),
            text(a.getString(R.string.by_others), 15.5, strong = true).top(24), places.box.wide().top(4), nothing.top(10),
            songRow, row(you, load.sides(12, 0)).wide().top(20),
        ).pad(0, 2, 20)
    }

    private val meter = Meter()

    override fun update() {
        val c = Hub.at
        gone.shown = Hub.there == false
        goneTitle.say(a.getString(R.string.no_answer, c?.name))
        goneText.say(a.getString(if (c?.isPhone == true) R.string.not_started else R.string.no_answer_note))
        instead.shown = Hub.own.there && c?.isPhone == false
        host.shown = Hub.serving || Hub.standing != null
        hostText.say(
            when {
                Hub.standsIn -> a.getString(R.string.took_over, Hub.computer?.name)
                Hub.serving -> a.getString(R.string.open_address)
                else -> a.getString(R.string.other_took_over, Hub.computer?.name)
            },
        )
        hostAt.say(if (Hub.serving) Hub.own.address() ?: a.getString(R.string.no_wifi) else Hub.standing?.name.orEmpty())
        host.isClickable = Hub.serving
        guests.show(Hub.guests)

        val near = Hub.devices.filter(Hub::device)
        devices.show(near)
        swipe.shown = near.isNotEmpty()
        alone.shown = near.isEmpty()
        val all = Hub.fromOthers
        places.show(all.orEmpty())
        nothing.shown = all.isNullOrEmpty()
        nothing.say(a.getString(if (all == null && Hub.there != false) R.string.looking_up else R.string.nothing_shared))

        val mine = Hub.shares
        youWhat.say(if (mine.isEmpty()) a.getString(R.string.nothing_yet) else if (mine.size == 1) mine[0].pick.title else a.resources.getQuantityString(R.plurals.things, mine.size, mine.size))
        val people = mine.flatMap { it.share?.uses().orEmpty() }.map { it.by }.distinct().size
        youWho.say(if (mine.isEmpty()) a.getString(R.string.tap_to_share) else if (people == 0) a.getString(R.string.nobody_now) else a.resources.getQuantityString(R.plurals.people, people, people))
        val coming = Transfers.getting.filter { it.going }
        loadWhat.say(if (coming.isEmpty()) a.getString(R.string.none_now) else a.resources.getQuantityString(R.plurals.on_the_way, coming.size, coming.size))
        val speed = meter.perSecond(coming.sumOf { it.done.get() })
        loadHow.say(if (coming.isEmpty() && Hub.store.got.isEmpty()) a.getString(R.string.none_saved) else if (coming.isEmpty()) a.resources.getQuantityString(R.plurals.files_ready, Hub.store.got.size, Hub.store.got.size) else a.getString(R.string.speed, a.size(speed)))

        songRow.shown = Player.item?.song == true
        song.say(Player.item?.name.orEmpty())
        (songButton.getChildAt(0) as android.widget.ImageView).setImageResource(if (Player.plays) R.drawable.ic_pause else R.drawable.ic_play)
        songButton.contentDescription = a.getString(if (Player.plays) R.string.pause else R.string.play)
    }
}

/** Bytes per second, from a number that only grows. */
class Meter {
    private var at = 0L
    private var was = 0L
    private var last = 0L

    fun perSecond(now: Long): Long {
        val time = android.os.SystemClock.elapsedRealtime()
        if (time - at < 900) return last // it changed in between; this needs a whole second
        last = ((now - was).coerceAtLeast(0) * 1000 / (time - at)).takeIf { at > 0 } ?: 0
        at = time
        was = now
        return last
    }
}

/** Links and text that every device here sees. */
class NotesPage(private val a: MainActivity) : Page() {
    private val look = a.look
    override val tab = Screen.Notes
    private val list = Rows<Note>(look.column(), ::note)
    private val empty = look.text(a.getString(R.string.no_notes), 14, look.c.muted)
    private val clear = look.text(a.getString(R.string.clear_all), 13.5, look.c.accentText, true)
    private val typed = look.field(a.getString(R.string.write_note), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES).apply {
        maxLines = 4
        filters = arrayOf(InputFilter.LengthFilter(20_000))
    }

    override val body = with(look) {
        clear.pad(10, 14).tap(99) { a.confirm(a.getString(R.string.clear_notes), R.string.clear_all) { Hub.work.execute { try { Hub.server?.forgetNotes() } catch (_: java.io.IOException) { /* they're still there then */ }; Hub.main.post { Hub.look() } } } }
        column(
            row(title(a.getString(R.string.notes)).grow(), clear).wide(), text(a.getString(R.string.notes_note), 14, c.muted).top(2), empty.top(24), list.box.wide().top(8),
            text(a.getString(R.string.notes_gone), 13, c.accentText, true).wide().top(16).pad(12, 14).apply { gravity = Gravity.CENTER; background = shape(c.soft, 14) },
        ).pad(0, 8, 16)
    }
    override val foot = with(look) {
        val box = row(typed.apply { layoutParams = LinearLayout.LayoutParams(0, -2, 1f) }).pad(18, 2).apply { background = shape(c.card, 24, c.active); layoutParams = LinearLayout.LayoutParams(0, -2, 1f) }
        val send = press(R.drawable.ic_send, a.getString(R.string.send), c.onInk, 21) { send() }.apply { background = shape(c.ink, 99) }
        row(box, send.sides(10, 0)).pad(0, 10).apply { gravity = Gravity.BOTTOM }
    }

    private fun send() {
        val text = typed.text.toString()
        if (text.isBlank()) return
        val (to, name) = (Hub.server ?: return) to Hub.store.phone
        typed.setText("")
        Hub.work.execute {
            val fine = try { to.note(name, text) } catch (_: java.io.IOException) { false }
            Hub.main.post { if (fine) Hub.look() else { if (typed.text.isEmpty()) typed.setText(text); Hub.tell(a.getString(R.string.note_failed)) } }
        }
    }

    private fun note(n: Note): View = with(look) {
        val link = n.text.trim().takeIf { Regex("https?://\\S+", RegexOption.IGNORE_CASE).matches(it) }
        val words = text(n.text, 15, if (link != null) c.accentText else c.text, link != null).apply { if (link == null) setTextIsSelectable(true) }
        val end = row(
            text("${n.from.ifEmpty { a.getString(R.string.someone) }} · ${a.ago(n.at * 1000)}", 12.5, c.muted, lines = 1).grow(),
            *listOfNotNull(link?.let { press(R.drawable.ic_open, a.getString(R.string.open), size = 18) { browse(it) } }, press(R.drawable.ic_copy, a.getString(R.string.copy), size = 18) { copy(n.text) }).toTypedArray(),
        )
        column(words.wide(), end.wide()).wide().top(12).apply { background = shape(c.card, 18); setPaddingRelative(dp(18), dp(16), dp(6), dp(2)) }
    }

    private fun browse(link: String) = try {
        a.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link)))
    } catch (_: ActivityNotFoundException) {
        Hub.tell(a.getString(R.string.no_app))
    }

    private fun copy(text: String) {
        a.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, text))
        if (Build.VERSION.SDK_INT < 33) Hub.tell(a.getString(R.string.copied)) // newer ones show it themselves
    }

    override fun update() {
        val all = Hub.notes.asReversed()
        list.show(all)
        empty.shown = all.isEmpty()
        clear.shown = all.isNotEmpty()
        all.firstOrNull()?.let { if (it.id != Hub.store.seenNote) Hub.store.seenNote = it.id }
    }
}

@SuppressLint("UseSwitchCompatOrMaterialCode") // those come with a library
class SettingsPage(private val a: MainActivity) : Page() {
    private val look = a.look
    override val tab = Screen.Settings
    private val guests = guests(a)
    private val pin = look.text("", 14, look.c.accentText, true)
    private val name = look.text("", 14, look.c.accentText, true, 1).apply { maxWidth = look.dp(170) }
    private val host = look.text("", 14, look.c.accentText, true, 1).apply { maxWidth = look.dp(170) }
    private val approve = switch { on -> Hub.setOwn { ownApprove = on } }
    private val tv = switch { on -> Hub.setOwn { ownTv = on } }
    private val accepts = switch { on -> Hub.store.accepts = on; Hub.again(); Hub.changed() }
    private val standing = look.text("", 12.5, look.c.muted)

    override val body = with(look) {
        column(
            title(a.getString(R.string.settings)), guests.box.wide().top(6),
            part(R.string.when_host), standing.top(4),
            group(
                setting(R.string.pin, R.string.pin_note, pin) { askPin() }, setting(R.string.approve, R.string.approve_note, approve) { approve.toggle() }, setting(R.string.tv, R.string.tv_note, tv) { tv.toggle() },
            ),
            part(R.string.this_phone),
            group(
                setting(R.string.name, null, name) { a.askName() }, setting(R.string.accept_files, R.string.accept_files_note, accepts) { accepts.toggle() },
                setting(R.string.host, R.string.host_note, host) { Screens.go(if (Hub.serving) Screen.HandOver else Screen.Choose) },
            ),
        ).pad(0, 8, 20)
    }

    private fun part(name: Int) = look.text(a.getString(name), 13, look.c.muted, true).run { with(look) { top(22) } }

    private fun switch(does: (Boolean) -> Unit) = Switch(a).apply {
        // Android's own track is see-through, so "on" would look much like "off"
        val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
        trackDrawable = GradientDrawable().apply {
            cornerRadius = look.dp(13).toFloat()
            color = ColorStateList(states, intArrayOf(look.c.accent, look.c.active))
            setSize(look.dp(48), look.dp(26))
        }
        thumbDrawable = InsetDrawable(GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(-1); setSize(look.dp(20), look.dp(20)) }, look.dp(3))
        isClickable = false // the whole row is
        isFocusable = false
        setOnCheckedChangeListener { _, on -> if (!setting) does(on) }
    }
    private var setting = false

    private fun setting(name: Int, about: Int?, end: View, does: () -> Unit) = with(look) {
        val words = column(text(a.getString(name), 15, strong = true), *listOfNotNull(about?.let { text(a.getString(it), 12.5, c.muted).top(3) }).toTypedArray()).grow().sides(0, 12)
        row(words, end).pad(18, 12).wide().apply { minimumHeight = dp(58) }.tap(18, null, does)
    }

    private fun group(vararg rows: View) = with(look) {
        val all = rows.flatMapIndexed { i, v -> if (i == 0) listOf(v) else listOf(line().sides(18, 18), v) }
        column(*all.toTypedArray()).wide().top(10).apply { background = shape(c.card, 18) }
    }

    private fun askPin() = a.ask(R.string.pin, R.string.pin_ask, Hub.store.ownPin, a.getString(R.string.pin_hint), InputType.TYPE_CLASS_NUMBER, R.string.save) { typed ->
        if (typed.isNotEmpty() && !Regex("\\d{4,12}").matches(typed)) a.getString(R.string.pin_wrong) else { Hub.setOwn { ownPin = typed }; null }
    }

    override fun update() {
        guests.show(Hub.guests)
        setting = true
        approve.isChecked = Hub.store.ownApprove
        tv.isChecked = Hub.store.ownTv
        accepts.isChecked = Hub.store.accepts
        setting = false
        val now = Hub.store.ownPin
        pin.say(if (now.isEmpty()) a.getString(R.string.off) else a.resources.getQuantityString(R.plurals.digits, now.length, now.length))
        name.say(Hub.store.phone)
        host.say(Hub.at?.name.orEmpty())
        standing.shown = Hub.standsIn
        standing.say(a.getString(R.string.standing_rules, Hub.computer?.name))
    }
}

/** After a QR code was scanned. */
class PairedPage(private val a: MainActivity) : Page() {
    private val look = a.look
    override val tab = Screen.Home
    private val title = look.text("", 22, strong = true).apply { gravity = Gravity.CENTER }
    override val body = with(look) {
        val done = android.widget.FrameLayout(a).apply {
            background = shape(c.okSoft, 99)
            addView(icon(R.drawable.ic_check, c.ok), android.widget.FrameLayout.LayoutParams(dp(44), dp(44), Gravity.CENTER))
            layoutParams = LinearLayout.LayoutParams(dp(88), dp(88))
        }
        fun middle(s: Int) = text(a.getString(s), 14.5, c.muted).apply { gravity = Gravity.CENTER }
        column(done, title.wide().top(26), middle(R.string.paired_note).wide().top(10), button(a.getString(R.string.see_shared)) { Screens.only(Screen.Home) }.wide().top(34)).apply { gravity = Gravity.CENTER }.pad(0, 20)
    }

    override fun update() = title.say(a.getString(R.string.paired, Hub.at?.name))
}

/** Which device should be the host in this phone's place? */
class HandOverPage(private val a: MainActivity) : Page() {
    private val look = a.look
    private var picked: Any? = null
    override val head = a.header(a.getString(R.string.who_hosts))
    private val list = Rows<Pair<Any, Boolean>>(look.column()) { (one, on) -> choice(one, on) }
    private val nobody = with(look) { text(a.getString(R.string.no_other_host), 14, c.muted).pad(18, 18).wide().top(16).apply { background = shape(c.card, 18) } }
    private val busy = look.text("", 14, look.c.accentText, true)

    override val body = with(look) {
        val leave = text(a.getString(R.string.just_connect), 14, c.accentText, true).pad(0, 14).tap(12) { Screens.go(Screen.Choose) }
        column(text(a.getString(R.string.all_move), 14, c.muted).top(4), list.box.wide().top(6), nobody, text(a.getString(R.string.host_stays), 13.5, c.muted).top(18), busy.top(14), leave.top(8)).pad(0, 4, 16)
    }
    private val go = look.button("") { hand() }
    override val foot = with(look) { column(go.wide(), button(a.getString(R.string.stay_host), false) { Hub.stayHost(); Screens.back() }.wide().top(10)).pad(0, 10, 16) }

    private fun nameOf(one: Any?) = (one as? Computer)?.name ?: (one as? Device)?.name ?: ""

    private fun choice(one: Any, on: Boolean): View = with(look) {
        val about = a.getString(if (one is Computer) R.string.runs_lanshare else R.string.has_app)
        val dot = View(a).apply {
            background = if (on) shape(c.surface, 99, c.accent, 6) else shape(c.surface, 99, c.strong, 2)
            layoutParams = LinearLayout.LayoutParams(dp(20), dp(20))
        }
        item(tile(if (one is Computer) R.drawable.ic_laptop else R.drawable.ic_phone, 42, true), text(nameOf(one), 15.5, strong = true, lines = 1), text(about, 13, c.muted), dot).pad(16, 13).wide().top(10)
            .apply { background = if (on) shape(c.soft, 18, c.accent, 2) else shape(c.card, 18); isSelected = on }.tap(18, "${nameOf(one)}, $about") { picked = one; update() }
    }

    private fun hand() {
        when (val one = picked) {
            is Computer -> Hub.connect(one)
            is Device -> Hub.handOver(one)
        }
    }

    override fun update() {
        val all: List<Any> = Hub.nearby.filter { it.url != Hub.own.address() } + Hub.devices.filter { it.host && Hub.device(it) }
        if (picked !in all) picked = all.firstOrNull()
        list.show(all.map { it to (it == picked) })
        nobody.shown = all.isEmpty()
        go.shown = all.isNotEmpty()
        val waits = Hub.handing
        val can = waits == null && !Hub.asking
        go.isEnabled = can
        go.alpha = if (can) 1f else .4f
        (go.getChildAt(0) as android.widget.TextView).say(a.getString(R.string.hand_over_to, nameOf(picked)))
        go.contentDescription = a.getString(R.string.hand_over_to, nameOf(picked))
        busy.shown = !can
        busy.say(if (waits != null) a.getString(R.string.waiting_for, waits) else a.getString(R.string.connecting))
    }
}
