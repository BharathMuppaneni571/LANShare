package com.breysonlabs.lanshare

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.app.Dialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import com.breysonlabs.lanshare.core.Finder

/** One of the screens. `update` is called whenever something changed, and every second. */
abstract class Page {
    abstract val body: View

    /** In place of the app's name at the top. */
    open val head: View? = null

    /** Stays at the bottom while the body scrolls. */
    open val foot: View? = null

    /** False for a body that scrolls by itself, or not at all. */
    open val scrolls = true

    /** Uses the whole width, up to the edges of the phone. */
    open val wide = false

    /** The tab that it belongs to, or null for a screen without the bar. */
    open val tab: Screen? = null
    abstract fun update()

    /** It's its turn, maybe again. */
    open fun shown() = Unit

    /** False if "back" should do its usual. */
    open fun back() = false
}

class MainActivity : Activity() {
    lateinit var look: Look
        private set
    private lateinit var frame: LinearLayout
    private lateinit var top: FrameLayout
    private lateinit var brand: View
    private lateinit var pill: LinearLayout
    private lateinit var pillName: TextView
    private lateinit var pillDot: View
    private lateinit var middle: FrameLayout
    private lateinit var foot: FrameLayout
    private lateinit var tabs: LinearLayout
    private val marks = ArrayList<Triple<Screen, LinearLayout, View>>()
    private var side = 0
    private var bare = false

    /** The open screen and the ones behind it, which are still as they were when it's their turn again. */
    private val pages = HashMap<Screen, Page>()
    private val roots = HashMap<Screen, View>()
    private var showing: Screen? = null
    private val page get() = pages[showing]
    private val update = ::render
    private val clock = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            page?.update()
            clock.postDelayed(this, 1000)
        }
    }

    /** Only there while "back" goes to another screen; otherwise it leaves the app, with Android's own animation. */
    private var goesBack: OnBackInvokedCallback? = null

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        look = Look(this)
        side = look.dp(maxOf(24, (resources.configuration.screenWidthDp - 560) / 2)) // a tablet doesn't get rows that are a metre wide
        with(look) {
            pillDot = View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(dp(8), dp(8)) }
            pillName = text("", 13, strong = true, lines = 1).apply { maxWidth = dp(150) }
            pill = row(pillDot, pillName.sides(7, 0)).pad(12, 8).tap(99) { Screens.go(if (Hub.serving) Screen.HandOver else Screen.Choose) }
            val logo = FrameLayout(this@MainActivity).apply {
                background = shape(getColor(R.color.logo), 11)
                addView(icon(R.drawable.ic_wifi, -1), FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER))
                layoutParams = LinearLayout.LayoutParams(dp(36), dp(36))
            }
            brand = row(logo, text(getString(R.string.app_name), 18, strong = true, lines = 1).grow().sides(12, 8), pill).apply { minimumHeight = dp(48) }
            top = FrameLayout(this@MainActivity).pad(0, 12, 8)
            middle = FrameLayout(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(-1, 0, 1f) }
            foot = FrameLayout(this@MainActivity)
            tabs = tabBar()
            frame = column(top.wide(), middle, foot.wide(), tabs.wide())
            frame.setOnApplyWindowInsetsListener { v, all ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val i = all.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                    if (bare) v.setPadding(0, 0, 0, 0) else v.setPadding(i.left, i.top, i.right, i.bottom)
                    tabs.shown = !bare && page?.tab != null && !all.isVisible(WindowInsets.Type.ime()) // the keyboard needs the room
                }
                all
            }
        }
        setContentView(frame)
        bars()
        if (saved == null) arrived(intent)
        render()
    }

    private fun bars() {
        if (Build.VERSION.SDK_INT >= 30) {
            val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (look.dark) 0 else light, light)
        } else if (!look.dark) {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        }
    }

    private fun tabBar() = with(look) {
        val all = listOf(
            Triple(Screen.Home, R.drawable.ic_home, R.string.home), Triple(Screen.Pick, R.drawable.ic_upload, R.string.share),
            Triple(Screen.Notes, R.drawable.ic_clipboard, R.string.notes), Triple(Screen.Settings, R.drawable.ic_gear, R.string.settings),
        ).map { (screen, icon, name) ->
            val dot = View(this@MainActivity).apply { background = shape(c.accent, 99, c.surface, 1.5) }
            val mark = FrameLayout(this@MainActivity).apply {
                addView(icon(icon, c.muted), FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER))
                addView(dot, FrameLayout.LayoutParams(dp(10), dp(10), Gravity.CENTER).apply { leftMargin = dp(11); bottomMargin = dp(10) })
                layoutParams = LinearLayout.LayoutParams(dp(56), dp(28))
            }
            val one = column(mark, text(getString(name), 12, c.muted, lines = 1).top(4)).apply { gravity = Gravity.CENTER_HORIZONTAL }.pad(0, 8, 6)
            one.layoutParams = LinearLayout.LayoutParams(0, -2, 1f)
            marks += Triple(screen, one, dot)
            one.tap(16, getString(name)) { Screens.tab(screen) }
        }
        column(line(), row(*all.toTypedArray()).pad(8, 0).wide())
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        arrived(intent)
    }

    /** "Open in the app" on LAN Share's page, which is where its QR code leads. */
    private fun arrived(intent: Intent) {
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return // opened again from the recent apps, which repeats what opened it first
        val at = intent.data?.takeIf { it.scheme == "lanshare" } ?: return
        val url = "http://${at.encodedAuthority}"
        if (Finder.isHome(url)) Hub.pair(url)
    }

    override fun onStart() {
        super.onStart()
        Hub.watch(update)
        Hub.front()
        clock.post(tick)
        render()
    }

    override fun onStop() {
        clock.removeCallbacks(tick)
        Hub.back()
        Hub.unwatch(update)
        if (Player.item?.film == true && !isChangingConfigurations) Player.pause()
        super.onStop()
    }

    override fun onDestroy() {
        asked?.second?.dismiss()
        super.onDestroy()
    }

    private fun make(s: Screen): Page = when (s) {
        Screen.Choose -> ComputerPage(this)
        Screen.Paired -> PairedPage(this)
        Screen.HandOver -> HandOverPage(this)
        Screen.Home -> HomePage(this)
        Screen.Pick -> PickPage(this)
        Screen.Sharing -> SharingPage(this)
        Screen.Notes -> NotesPage(this)
        Screen.Settings -> SettingsPage(this)
        Screen.Downloads -> DownloadsPage(this)
        Screen.Play -> PlayPage(this)
        is Screen.Folder -> FolderPage(this, s.place, s.path)
        is Screen.Send -> SendPage(this, s.to)
    }

    private fun render() {
        val now = Screens.now
        if (showing != now) {
            val first = showing == null
            showing = now
            pages.keys.retainAll(Screens.stack.toSet())
            roots.keys.retainAll(pages.keys)
            val next = pages.getOrPut(now) { make(now) }
            val root = roots.getOrPut(now) { if (next.scrolls) ScrollView(this).apply { isFillViewport = true; isVerticalScrollBarEnabled = false; addView(next.body) } else next.body }
            val edge = if (next.wide) 0 else side
            for (v in listOf(root, next.foot)) v?.setPaddingRelative(edge, v.paddingTop, edge, v.paddingBottom)
            top.setPaddingRelative(side, top.paddingTop, side, top.paddingBottom)
            fill(top, next.head ?: brand)
            fill(middle, root)
            fill(foot, next.foot)
            tabs.shown = next.tab != null
            for ((screen, one, _) in marks) {
                val on = screen == next.tab
                val (mark, name) = one.getChildAt(0) as FrameLayout to one.getChildAt(1) as TextView
                mark.background = if (on) look.shape(look.c.soft, 99) else null
                val color = if (on) look.c.accentText else look.c.muted
                (mark.getChildAt(0) as android.widget.ImageView).imageTintList = android.content.res.ColorStateList.valueOf(color)
                name.setTextColor(color)
                name.typeface = if (on) look.bold else look.regular
                one.isSelected = on
            }
            next.shown()
            if (!first) root.apply { alpha = 0f; animate().alpha(1f).duration = 160 }
        }
        page?.update()
        for ((screen, _, dot) in marks) dot.shown = when (screen) {
            Screen.Notes -> Screens.now != Screen.Notes && Hub.notes.any { it.id > Hub.store.seenNote && it.from != Hub.store.phone }
            Screen.Settings -> Hub.guests.isNotEmpty()
            else -> false
        }
        val c = Hub.at
        pill.shown = c != null
        if (c != null) {
            val fine = Hub.there == true
            pillName.say(c.name)
            pillName.setTextColor(if (fine) look.c.ok else look.c.muted)
            pillDot.background = look.shape(if (fine) look.c.ok else look.c.active, 99)
            pill.background = look.shape(if (fine) look.c.okSoft else look.c.card, 99)
            pill.contentDescription = "${c.name}. ${getString(if (Hub.serving) R.string.who_hosts else R.string.choose_title)}"
        }
        question()
        Hub.notice?.let { Hub.notice = null; Toast.makeText(this, it, Toast.LENGTH_LONG).show() }
        if (Hub.busy && !askedToNotify && Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            askedToNotify = true
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
        if (Build.VERSION.SDK_INT >= 33) listenForBack()
    }

    private fun fill(box: FrameLayout, v: View?) {
        if (box.childCount == 1 && box.getChildAt(0) === v) return
        box.removeAllViews()
        if (v == null) return
        (v.parent as? ViewGroup)?.removeView(v)
        box.addView(v)
    }

    /** A back arrow, a title, and maybe a line under it and a button at the end. */
    fun header(title: CharSequence, about: TextView? = null, end: View? = null): View = with(look) {
        val back = press(R.drawable.ic_left, getString(R.string.back), c.text, 24) { Screens.back() }
        val words = column(text(title, 19, strong = true, lines = 1).apply { if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true }, *listOfNotNull(about?.top(3)).toTypedArray()).grow().sides(4, 4)
        row(back, words, *listOfNotNull(end).toTypedArray()).apply { minimumHeight = dp(48); setPaddingRelative(0, 0, 0, 0); translationX = -dp(12).toFloat() * if (layoutDirection == View.LAYOUT_DIRECTION_RTL) -1 else 1 }
    }

    /** Only the page, without anything around it, for a film. */
    @SuppressLint("SourceLockedOrientationActivity") // only until the person goes back
    fun full(on: Boolean, lying: Boolean) {
        if (bare == on) return
        bare = on
        top.shown = !on
        foot.shown = !on
        tabs.shown = !on && page?.tab != null
        frame.setBackgroundColor(if (on) Color.BLACK else Color.TRANSPARENT)
        requestedOrientation = if (!on) ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED else if (lying) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (Build.VERSION.SDK_INT >= 30) window.insetsController?.run {
            systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            if (on) hide(WindowInsets.Type.systemBars()) else show(WindowInsets.Type.systemBars())
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = if (on) View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY else 0
            if (!on) bars()
        }
        frame.requestApplyInsets()
    }

    // ---- questions that come from elsewhere ----

    private var asked: Pair<Any, Dialog>? = null

    private fun question() {
        val (offer, host) = Transfers.offers.firstOrNull() to Hub.hostAsk
        val (pair, unsafe) = Hub.pairAsk to Hub.unsafe
        val key: Any? = offer ?: host?.let { "host $it" } ?: pair ?: unsafe
        if (asked?.first == key) return
        asked?.second?.dismiss()
        asked = null
        if (key == null || isFinishing) return
        val dialog = when {
            offer != null -> card(
                R.drawable.ic_laptop, offer.from, resources.getQuantityString(R.plurals.wants_to_send, offer.files.size, count(offer.files.size)),
                offer.files.take(5).map { (name, n) -> name to size(n) } + listOfNotNull((offer.files.size - 5).takeIf { it > 0 }?.let { getString(R.string.and_more, count(it)) to "" }),
                getString(R.string.saved_where), R.string.decline to { Transfers.answer(offer, false) }, R.string.accept to { allowSaving { Transfers.answer(offer, true) } },
            )
            host != null -> card(R.drawable.ic_phone, host, getString(R.string.asks_to_host), emptyList(), getString(R.string.asks_to_host_note), R.string.decline to { Hub.answerHost(false) }, R.string.accept to { Hub.answerHost(true) })
            pair != null -> card(R.drawable.ic_laptop, pair.name, getString(R.string.pair_moves), emptyList(), getString(R.string.pair_moves_note), R.string.cancel to { Hub.stayHere() }, R.string.connect to { Hub.pairAsk = null; Hub.pairNow(pair) })
            else -> card(R.drawable.ic_laptop, unsafe!!.first, getString(R.string.no_pin_there), emptyList(), getString(R.string.no_pin_there_note), R.string.stay_host to { Hub.stayHost() }, R.string.hand_over to { Hub.unsafe = null; unsafe.second() })
        }
        asked = key to dialog
    }

    private fun card(icon: Int, title: String, text: String, rows: List<Pair<String, String>>, note: String, no: Pair<Int, () -> Unit>, yes: Pair<Int, () -> Unit>): Dialog = with(look) {
        val dialog = Dialog(this@MainActivity, android.R.style.Theme_DeviceDefault_Dialog_NoActionBar)
        fun centered(t: TextView) = t.wide().apply { gravity = Gravity.CENTER }
        val list = rows.map { (a, b) -> row(text(a, 14.5, lines = 1).grow().sides(0, 12), text(b, 13, c.muted)).pad(0, 8).wide() }
        val buttons = row(button(getString(no.first), false, height = 50) { dialog.dismiss(); no.second() }.grow(), button(getString(yes.first), height = 50) { dialog.dismiss(); yes.second() }.grow().sides(10, 0))
        val all = column(
            column(tile(icon, 60, true)).wide().apply { gravity = Gravity.CENTER }, centered(text(title, 20, strong = true, lines = 2)).top(14), centered(text(text, 14.5, c.muted)).top(6),
            *listOfNotNull(column(*list.toTypedArray()).wide().top(12).takeIf { list.isNotEmpty() }).toTypedArray(), buttons.wide().top(20), centered(text(note, 12.5, c.muted)).top(14),
        ).pad(22, 24).apply { background = shape(if (dark) c.card else c.surface, 28) }
        dialog.setContentView(ScrollView(this@MainActivity).apply { addView(all) })
        dialog.window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
        dialog.window?.setLayout(minOf(resources.displayMetrics.widthPixels - dp(40), dp(420)), ViewGroup.LayoutParams.WRAP_CONTENT)
        dialog.setCanceledOnTouchOutside(false)
        dialog.setOnCancelListener { no.second() }
        dialog.show()
        dialog
    }

    // ---- back ----

    private fun goBack() {
        if (page?.back() != true) Screens.back()
    }

    private fun canGoBack() = bare || Screens.before() != null

    @SuppressLint("NewApi") // called on 33 and up
    private fun listenForBack() {
        val now = goesBack
        if (canGoBack() && now == null) goesBack = OnBackInvokedCallback { goBack() }.also { onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, it) }
        else if (!canGoBack() && now != null) { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(now); goesBack = null }
    }

    @Deprecated("Android 12 and older")
    @SuppressLint("GestureBackNavigation") // newer ones use listenForBack
    override fun onBackPressed() {
        @Suppress("DEPRECATION")
        if (canGoBack()) goBack() else super.onBackPressed()
    }

    // ---- picking ----

    private var sendTo: com.breysonlabs.lanshare.core.Device? = null

    fun pick(folder: Boolean) = pick(if (folder) FOLDER else FILES)
    fun pickFor(to: com.breysonlabs.lanshare.core.Device) { sendTo = to; pick(SEND) }

    private fun pick(what: Int) {
        val ask = if (what == FOLDER) Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        else Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        try {
            @Suppress("DEPRECATION") // the new way is in a library
            startActivityForResult(ask, what)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_picker, Toast.LENGTH_LONG).show()
        }
    }

    @Deprecated("The new way is in a library")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (result != RESULT_OK || data == null || request !in listOf(FOLDER, FILES, SEND)) return
        val many = data.clipData
        val uris = if (many != null) List(many.itemCount) { many.getItemAt(it).uri } else listOfNotNull(data.data)
        if (request == SEND) {
            val to = sendTo ?: (Screens.now as? Screen.Send)?.to ?: return
            Hub.read(false, uris) { found -> if (found != null) Transfers.send(to, found.files.toList()) else Hub.tell(getString(R.string.gone, getString(R.string.files))) }
            return
        }
        for (uri in uris) try { // so that it can be shared again tomorrow with one tap
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) { // this app's files are only lent for now
        }
        Hub.share("", request == FOLDER, uris)
    }

    /** Android 9 and older ask before an app may put something in Downloads. */
    fun allowSaving(then: () -> Unit) {
        if (Build.VERSION.SDK_INT >= 29 || checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED) return then()
        afterAllowed = then
        requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), SAVE)
    }

    private var afterAllowed: (() -> Unit)? = null

    override fun onRequestPermissionsResult(request: Int, permissions: Array<out String>, results: IntArray) {
        if (request == SAVE) afterAllowed.also { afterAllowed = null }?.takeIf { results.firstOrNull() == PackageManager.PERMISSION_GRANTED }?.invoke()
        else if (ShareService.running) startForegroundService(Intent(this, ShareService::class.java)) // the notification is there from the start, but shows only once it's allowed
    }

    /** Asks for one line of text. `done` returns what's wrong with it, or null to close. */
    fun ask(title: Int, note: Int?, now: String, hint: String?, kind: Int, yes: Int, done: (String) -> String?) {
        val field = EditText(this).apply {
            setText(now)
            setSelection(now.length)
            this.hint = hint
            inputType = kind
            filters = arrayOf(InputFilter.LengthFilter(80))
            imeOptions = EditorInfo.IME_ACTION_DONE
            contentDescription = getString(title)
        }
        val box = with(look) { FrameLayout(this@MainActivity).apply { addView(field) }.pad(20, 8, 0) }
        val dialog = AlertDialog.Builder(this).setTitle(title).setView(box).setPositiveButton(yes, null).setNegativeButton(R.string.cancel, null)
        if (note != null) dialog.setMessage(note)
        dialog.create().apply {
            window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
            show()
            val send = { done(field.text.toString()).let { if (it == null) dismiss() else field.error = it } }
            getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener { send() } // set here, so that a mistake doesn't close it
            field.setOnEditorActionListener { _, _, _ -> send(); true }
            field.requestFocus()
        }
    }

    fun confirm(text: String, yes: Int, does: () -> Unit) {
        AlertDialog.Builder(this).setMessage(text).setPositiveButton(yes) { _, _ -> does() }.setNegativeButton(R.string.cancel, null).show()
    }

    fun askName() = ask(R.string.rename_title, null, Hub.store.phone, null, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_WORDS, R.string.save) { Hub.rename(it); null }

    private companion object {
        const val FOLDER = 1
        const val FILES = 2
        const val SEND = 3
        const val SAVE = 4
        var askedToNotify = false
    }
}
