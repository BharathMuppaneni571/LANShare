package com.breysonlabs.lanshare

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputFilter
import android.text.InputType
import android.view.View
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
import com.breysonlabs.lanshare.core.Gate

/** One of the three screens. `update` is called whenever something changed, and every second while sharing. */
abstract class Page {
    abstract val body: View

    /** Stays at the bottom while the body scrolls. */
    open val foot: View? = null
    abstract fun update()
}

class MainActivity : Activity() {
    lateinit var look: Look
        private set
    private lateinit var frame: LinearLayout
    private lateinit var pill: LinearLayout
    private lateinit var pillName: TextView
    private lateinit var pillDot: View
    private lateinit var scroll: ScrollView
    private lateinit var foot: FrameLayout
    private var page: Page? = null
    private var showing: Screen? = null
    private val update = ::render
    private val clock = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            if (showing == Screen.SHARING) page?.update()
            clock.postDelayed(this, 1000)
        }
    }

    /** Only there while "back" goes to another screen; otherwise it leaves the app, with Android's own animation. */
    private var goesBack: OnBackInvokedCallback? = null

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        look = Look(this)
        with(look) {
            pillDot = View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(dp(8), dp(8)) }
            pillName = text("", 13, strong = true, lines = 1).apply { maxWidth = dp(150) }
            pill = row(pillDot, pillName.sides(7, 0)).pad(12, 8).tap(99) { Hub.screen = Screen.COMPUTER; Hub.changed() }
            val logo = FrameLayout(this@MainActivity).apply {
                background = shape(getColor(R.color.logo), 11)
                addView(icon(R.drawable.ic_wifi, -1), FrameLayout.LayoutParams(dp(22), dp(22), android.view.Gravity.CENTER))
                layoutParams = LinearLayout.LayoutParams(dp(36), dp(36))
            }
            val head = row(logo, text(getString(R.string.app_name), 18, strong = true, lines = 1).grow().sides(12, 8), pill).wide().apply { minimumHeight = dp(48) }
            scroll = ScrollView(this@MainActivity).apply { isFillViewport = true; clipToPadding = false; isVerticalScrollBarEnabled = false }
            foot = FrameLayout(this@MainActivity)
            frame = column(head.pad(0, 12, 8), scroll.apply { layoutParams = LinearLayout.LayoutParams(-1, 0, 1f) }, foot.wide())
            val side = dp(maxOf(24, (resources.configuration.screenWidthDp - 560) / 2)) // a tablet doesn't get rows that are a metre wide
            frame.setPaddingRelative(side, 0, side, 0)
            frame.setOnApplyWindowInsetsListener { v, all ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val i = all.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                    v.setPadding(side + i.left, i.top, side + i.right, i.bottom)
                }
                all
            }
        }
        setContentView(frame)
        if (Build.VERSION.SDK_INT >= 30) {
            val bars = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (look.dark) 0 else bars, bars)
        } else if (!look.dark) {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        }
        render()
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
        super.onStop()
    }

    private fun render() {
        if (showing != Hub.screen) {
            val first = showing == null
            showing = Hub.screen
            val next = when (Hub.screen) {
                Screen.COMPUTER -> ComputerPage(this)
                Screen.PICK -> PickPage(this)
                Screen.SHARING -> SharingPage(this)
            }
            page = next
            scroll.removeAllViews()
            scroll.addView(next.body)
            scroll.scrollTo(0, 0)
            foot.removeAllViews()
            next.foot?.let(foot::addView)
            if (!first) for (v in listOf(next.body, next.foot)) v?.apply { alpha = 0f; animate().alpha(1f).duration = 160 }
        }
        page?.update()
        val c = Hub.computer
        pill.shown = c != null && Hub.screen != Screen.COMPUTER
        if (c != null) {
            val there = if (Hub.shares.isEmpty()) Hub.gate == Gate.OPEN else Hub.shares.any { it.connected }
            val by = if (Hub.serving) Hub.thisPhone else c
            pillName.say(by.name)
            pillName.setTextColor(if (there) look.c.ok else look.c.muted)
            pillDot.background = look.shape(if (there) look.c.ok else look.c.active, 99)
            pill.background = look.shape(if (there) look.c.okSoft else look.c.card, 99)
            pill.contentDescription = "${by.name}. ${getString(R.string.choose_title)}"
        }
        Hub.notice?.let { Hub.notice = null; Toast.makeText(this, it, Toast.LENGTH_LONG).show() }
        if (Build.VERSION.SDK_INT >= 33) listenForBack()
    }

    // ---- back ----

    private fun before(): Screen? = when (Hub.screen) {
        Screen.COMPUTER -> if (Hub.computer == null || Hub.gate != Gate.OPEN) null else if (Hub.shares.isEmpty()) Screen.PICK else Screen.SHARING
        Screen.PICK -> if (Hub.shares.isEmpty()) null else Screen.SHARING
        Screen.SHARING -> null
    }

    private fun goBack() = before()?.let { Hub.screen = it; Hub.changed() }

    @SuppressLint("NewApi") // called on 33 and up
    private fun listenForBack() {
        val wanted = before() != null
        val now = goesBack
        if (wanted && now == null) goesBack = OnBackInvokedCallback { goBack() }.also { onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, it) }
        else if (!wanted && now != null) { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(now); goesBack = null }
    }

    @Deprecated("Android 12 and older")
    @SuppressLint("GestureBackNavigation") // newer ones use listenForBack
    override fun onBackPressed() {
        @Suppress("DEPRECATION")
        if (goBack() == null) super.onBackPressed()
    }

    // ---- picking ----

    fun pick(folder: Boolean) {
        val ask = if (folder) Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        else Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        try {
            @Suppress("DEPRECATION") // the new way is in a library
            startActivityForResult(ask, if (folder) FOLDER else FILES)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_picker, Toast.LENGTH_LONG).show()
        }
    }

    @Deprecated("The new way is in a library")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (result != RESULT_OK || data == null || request !in listOf(FOLDER, FILES)) return
        val many = data.clipData
        val uris = if (many != null) List(many.itemCount) { many.getItemAt(it).uri } else listOfNotNull(data.data)
        for (uri in uris) try { // so that it can be shared again tomorrow with one tap
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) { // this app's files are only lent for now
        }
        share("", request == FOLDER, uris)
    }

    fun share(name: String, folder: Boolean, uris: List<Uri>) {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        Hub.share(name, folder, uris)
    }

    /** The notification is there from the start, but shows only once it's allowed. */
    override fun onRequestPermissionsResult(request: Int, permissions: Array<out String>, results: IntArray) {
        if (Hub.shares.isNotEmpty()) startForegroundService(Intent(this, ShareService::class.java))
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

    fun askName() = ask(R.string.rename_title, null, Hub.store.phone, null, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_WORDS, R.string.save) { Hub.rename(it); null }

    private companion object {
        const val FOLDER = 1
        const val FILES = 2
    }
}
