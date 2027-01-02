package com.breysonlabs.lanshare

import android.app.AlertDialog
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Matrix
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import java.io.IOException

/** A film, a song or a photo, and the ones after it. */
class PlayPage(private val a: MainActivity) : Page() {
    private val look = a.look
    override val wide = true
    private val title = look.text("", 17, strong = true, lines = 1)
    override val head = with(look) { row(press(R.drawable.ic_left, a.getString(R.string.back), c.text, 24) { Screens.back() }, title.grow().sides(4, 0)).apply { minimumHeight = dp(48); translationX = -dp(12).toFloat() } }

    // ---- the picture ----

    private val surface = SurfaceView(a).apply {
        holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) = Player.show(holder)
            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
            override fun surfaceDestroyed(holder: SurfaceHolder) = Player.show(null)
        })
    }
    private val photo = Zoom(a) { by -> Player.step(by) }
    private val note = with(look) { icon(R.drawable.ic_audio, c.accentText, 72) }
    private val wait = look.text("", 14, Color.WHITE, true)
    private val play = round(R.drawable.ic_play, R.string.play, 60) { Player.toggle(); stay() }
    private val less = round(null, R.string.back_ten, 46, "-10") { Player.seek(Player.at - 10_000); stay() }
    private val more = round(null, R.string.on_ten, 46, "+10") { Player.seek(Player.at + 10_000); stay() }
    private val at = look.text("", 12, Color.WHITE, true)
    private val end = look.text("", 12, Color.WHITE, true)
    private var dragging = false
    private val line = SeekBar(a).apply {
        progressTintList = android.content.res.ColorStateList.valueOf(look.c.accent)
        thumbTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
        progressBackgroundTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
        contentDescription = a.getString(R.string.place_in_it)
        setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar, to: Int, byHand: Boolean) { if (byHand) at.say(clock(to / 1000L)) }
            override fun onStartTrackingTouch(bar: SeekBar) { dragging = true }
            override fun onStopTrackingTouch(bar: SeekBar) { dragging = false; Player.seek(bar.progress); stay() }
        })
    }
    private val fullButton = look.press(R.drawable.ic_full, a.getString(R.string.full), Color.WHITE, 20) { turn(!full) }
    private val controls = with(look) {
        val middle = row(less, play.sides(34, 34), more)
        val bottom = column(row(at, View(a).apply { layoutParams = LinearLayout.LayoutParams(0, 1, 1f) }, end, fullButton).pad(16, 0).wide(), line.wide())
        FrameLayout(a).apply {
            setBackgroundColor(0x55000000)
            addView(middle, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER))
            addView(bottom, FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM))
        }
    }
    private val stage = FrameLayout(a).apply {
        setBackgroundColor(Color.BLACK)
        addView(surface, FrameLayout.LayoutParams(-1, -1, Gravity.CENTER))
        addView(photo, FrameLayout.LayoutParams(-1, -1))
        addView(note, FrameLayout.LayoutParams(look.dp(72), look.dp(72), Gravity.CENTER).apply { bottomMargin = look.dp(74) })
        addView(controls, FrameLayout.LayoutParams(-1, -1))
        addView(wait, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER_HORIZONTAL or Gravity.TOP).apply { topMargin = look.dp(18) })
        setOnClickListener { if (controls.shown) hide.run() else stay() }
        addOnLayoutChangeListener { _, l, t, r, b, _, _, _, _ -> if (r > l && b > t) post(::fit) }
    }
    private val hide = Runnable { if (Player.item?.film == true && Player.plays) controls.shown = false }

    /** The controls are needed, so leave them there for a while. */
    private fun stay() {
        controls.shown = true
        stage.removeCallbacks(hide)
        stage.postDelayed(hide, 3500)
    }

    private fun round(icon: Int?, says: Int, size: Int, words: String? = null, does: () -> Unit) = with(look) {
        FrameLayout(a).apply {
            background = shape(0x77000000, 99)
            addView(if (icon != null) icon(icon, Color.WHITE) else text(words!!, 13.5, Color.WHITE, true), FrameLayout.LayoutParams(if (icon != null) dp(size * .45) else -2, if (icon != null) dp(size * .45) else -2, Gravity.CENTER))
            layoutParams = LinearLayout.LayoutParams(dp(size), dp(size))
        }.tap(99, a.getString(says), does)
    }

    // ---- below it ----

    private val about = look.text("", 13.5, look.c.muted)
    private val failed = with(look) {
        column(text(a.getString(R.string.cant_play), 14.5, c.warn, true), text(a.getString(R.string.cant_play_note), 13.5, c.muted).top(6), button(a.getString(R.string.other_app), size = 14, height = 46) { Player.item?.let { Lent.open(a, it) } }.top(12))
            .pad(18, 16).wide().top(14).apply { background = shape(c.warnBg, 18) }
    }
    private val nextTitle = look.text("", 15.5, strong = true)
    private val next = Rows<Item>(look.column()) { i ->
        with(look) {
            val picture = ImageView(a).apply { scaleType = ImageView.ScaleType.CENTER_CROP }
            val tile = tile(iconFor(i.type), 46).apply { clipToOutline = true; addView(picture, FrameLayout.LayoutParams(-1, -1)) }
            Pictures.small(i, picture) {}
            item(tile, text(i.name, 15.5, strong = true, lines = 1), text(a.size(i.size), 13, c.muted), null).pad(0, 10).wide().tap(12, i.name) { Player.pick(i) }
        }
    }
    private val rest = with(look) {
        val save = button(a.getString(R.string.download), icon = R.drawable.ic_download, size = 15, height = 52) { Player.item?.let { i -> a.allowSaving { Transfers.download(i.place, i.path, i.size); Hub.tell(a.getString(R.string.downloading, i.name)) } } }
        val send = button(a.getString(R.string.send_to_any), false, R.drawable.ic_send, 15, 52) { send() }
        column(about, row(save.grow(), send.grow().sides(10, 0)).wide().top(12), failed, nextTitle.top(26), next.box.wide().top(2)).pad(24, 16, 20)
    }
    private val space = LinearLayout.LayoutParams(-1, 0)
    override val body = look.column(stage.apply { layoutParams = space }, rest)

    private fun send() {
        val i = Player.item ?: return
        val all = Hub.devices.filter(Hub::device)
        if (all.isEmpty()) return Hub.tell(a.getString(R.string.nobody_here))
        AlertDialog.Builder(a).setTitle(R.string.send_to_any).setItems(all.map { it.name }.toTypedArray()) { _, n ->
            Transfers.send(all[n], listOf(i.name to (i.source() ?: return@setItems)))
            Screens.go(Screen.Send(all[n]))
        }.show()
    }

    // ---- the whole screen ----

    private fun turn(on: Boolean) {
        full = on
        update()
        a.full(on, Player.item?.photo != true && Player.wide > Player.high)
    }

    override fun back(): Boolean {
        if (!full) return false
        turn(false)
        return true
    }

    /** As large as it can be without being cut off or stretched. */
    private fun fit() {
        val (w, h) = stage.width to stage.height
        val film = Player.item?.film == true
        val tall = minOf(h, w * Player.high / Player.wide)
        val p = surface.layoutParams
        val (wide, high) = if (film) tall * Player.wide / Player.high to tall else 1 to 1
        if (p.width != wide || p.height != high) { p.width = wide; p.height = high; surface.layoutParams = p }
    }

    private var shownItem: Item? = null

    override fun update() {
        val i = Player.item ?: return
        if (i !== shownItem) {
            shownItem = i
            title.say(i.name)
            about.say("${i.place.by?.let { a.getString(R.string.from, it) } ?: a.getString(R.string.on, Hub.at?.name)} · ${a.size(i.size)}")
            val after = Player.next.take(30)
            next.show(after)
            nextTitle.shown = after.isNotEmpty()
            nextTitle.say(a.getString(R.string.next_in, i.path.substringBeforeLast('/', "").substringAfterLast('/').ifEmpty { i.place.title }))
            photo.clear()
            if (i.photo) load(i)
            stay()
        }
        val moving = i.film || i.song
        surface.shown = i.film
        photo.shown = i.photo
        note.shown = i.song
        if (!moving) controls.shown = false else if (i.song || !Player.plays) controls.shown = true
        stage.setBackgroundColor(if (i.song && !full) look.c.soft else Color.BLACK)
        (play.getChildAt(0) as ImageView).setImageResource(if (Player.plays) R.drawable.ic_pause else R.drawable.ic_play)
        play.contentDescription = a.getString(if (Player.plays) R.string.pause else R.string.play)
        surface.keepScreenOn = i.film && Player.plays
        fullButton.shown = i.film
        failed.shown = Player.failed
        controls.alpha = if (Player.failed) .35f else 1f
        wait.shown = moving && !Player.ready && !Player.failed || i.photo && photo.empty
        wait.say(a.getString(if (i.photo && photo.broken) R.string.no_picture else R.string.loading))
        line.max = Player.length.coerceAtLeast(1)
        if (!dragging) { line.progress = Player.at; at.say(clock(Player.at / 1000L)) }
        end.say(clock(Player.length / 1000L))
        if (Player.plays && Player.at / 1000 % 10 == 0) Player.keep() // in case the phone runs out

        rest.shown = !full
        val screen = a.resources.displayMetrics
        val side = minOf(screen.widthPixels, look.dp(900))
        val want = when {
            full -> ViewGroup.LayoutParams.MATCH_PARENT
            i.photo -> screen.heightPixels * 55 / 100
            i.song -> look.dp(250)
            else -> minOf(side * Player.high / Player.wide, screen.heightPixels * 60 / 100)
        }
        if (space.height != want) { space.height = want; stage.requestLayout() }
        fit()
    }

    private fun load(i: Item) = Hub.work.execute {
        val made = try { Pictures.photo(i, 1400) } catch (_: IOException) { null } catch (_: OutOfMemoryError) { null }
        Hub.main.post { if (i === shownItem) { photo.show(made); update() } }
    }

    private companion object {
        /** Kept when the phone is turned, which makes this page anew. */
        var full = false
    }

    init {
        if (Player.item?.film != true) full = false
        if (full) a.window.decorView.post { a.full(true, Player.wide > Player.high) }
    }
}

/** A photo that can be made larger with two fingers or two taps, and swiped away to the next one. */
@android.annotation.SuppressLint("ViewConstructor") // only made here
class Zoom(context: Context, private val swiped: (Int) -> Unit) : ImageView(context) {
    private val now = Matrix()
    private var scale = 1f
    private var bitmap: Bitmap? = null
    var broken = false
        private set
    val empty get() = bitmap == null

    init {
        scaleType = ScaleType.MATRIX
    }

    fun clear() { bitmap = null; broken = false; setImageDrawable(null) }

    fun show(b: Bitmap?) {
        bitmap = b
        broken = b == null
        setImageBitmap(b)
        start()
    }

    /** The whole photo, in the middle. */
    private fun start() {
        val b = bitmap ?: return
        if (width == 0) return
        val s = minOf(width / b.width.toFloat(), height / b.height.toFloat())
        scale = 1f
        now.setScale(s, s)
        now.postTranslate((width - b.width * s) / 2, (height - b.height * s) / 2)
        imageMatrix = now
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) = start()

    private fun zoom(by: Float, x: Float, y: Float) {
        val to = (scale * by).coerceIn(1f, 6f)
        now.postScale(to / scale, to / scale, x, y)
        scale = to
        if (scale == 1f) start() else settle()
    }

    /** Its edges don't come further in than the screen's. */
    private fun settle() {
        val b = bitmap ?: return
        val r = android.graphics.RectF(0f, 0f, b.width.toFloat(), b.height.toFloat()).also(now::mapRect)
        val dx = if (r.width() <= width) width / 2 - r.centerX() else if (r.left > 0) -r.left else if (r.right < width) width - r.right else 0f
        val dy = if (r.height() <= height) height / 2 - r.centerY() else if (r.top > 0) -r.top else if (r.bottom < height) height - r.bottom else 0f
        now.postTranslate(dx, dy)
        imageMatrix = now
    }

    private val fingers = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean { zoom(d.scaleFactor, d.focusX, d.focusY); return true }
    })
    private val taps = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true
        override fun onDoubleTap(e: MotionEvent): Boolean { zoom(if (scale > 1f) 0f else 2.5f, e.x, e.y); return true }
        override fun onSingleTapConfirmed(e: MotionEvent) = performClick()
        override fun onScroll(from: MotionEvent?, to: MotionEvent, dx: Float, dy: Float): Boolean {
            if (scale > 1f) { now.postTranslate(-dx, -dy); settle() }
            return true
        }

        override fun onFling(from: MotionEvent?, to: MotionEvent, vx: Float, vy: Float): Boolean {
            if (scale == 1f && kotlin.math.abs(vx) > kotlin.math.abs(vy) * 1.5f) swiped(if (vx < 0) 1 else -1)
            return true
        }
    })

    @android.annotation.SuppressLint("ClickableViewAccessibility") // a tap is passed on above
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (scale > 1f || e.pointerCount > 1) parent.requestDisallowInterceptTouchEvent(true)
        fingers.onTouchEvent(e)
        taps.onTouchEvent(e)
        return true
    }
}
