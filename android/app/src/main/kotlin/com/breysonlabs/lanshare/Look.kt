package com.breysonlabs.lanshare

import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Typeface
import android.graphics.drawable.ClipDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/** The same colours as the computer's window (src/window/theme.rs). */
class Palette(
    val surface: Int, val card: Int, val ink: Int, val onInk: Int, val accent: Int, val accentText: Int, val soft: Int, val strong: Int, val active: Int,
    val text: Int, val muted: Int, val ok: Int, val okSoft: Int, val warn: Int, val warnBg: Int, val err: Int,
)

private fun hex(rgb: Int) = rgb or (0xFF shl 24)
private val LIGHT = Palette(
    surface = hex(0xFFFFFF), card = hex(0xF5F5F7), ink = hex(0x1D1D1F), onInk = hex(0xFFFFFF), accent = hex(0x4F46E5), accentText = hex(0x4F46E5), soft = hex(0xEEEDFD),
    strong = hex(0xD2D2D7), active = hex(0xB0B0B8), text = hex(0x1D1D1F), muted = hex(0x6E6E73), ok = hex(0x0B8A4A), okSoft = hex(0xE3F4EB), warn = hex(0xA35200), warnBg = hex(0xFFF4E0), err = hex(0xB91C1C),
)
private val DARK = Palette(
    surface = hex(0x1C1C1E), card = hex(0x2C2C2E), ink = hex(0xF5F5F7), onInk = hex(0x000000), accent = hex(0x8B8CF8), accentText = hex(0xA5A6FA), soft = hex(0x2A2A48),
    strong = hex(0x3A3A3D), active = hex(0x56565B), text = hex(0xF5F5F7), muted = hex(0xA1A1A6), ok = hex(0x34C77B), okSoft = hex(0x20372D), warn = hex(0xFFB340), warnBg = hex(0x3C2E1B), err = hex(0xFF6961),
)

/** Makes the pieces that the screens are put together from. Sizes are in dp, and text in sp, so it grows with the phone's text size. */
class Look(private val context: Context) {
    val dark = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    val c = if (dark) DARK else LIGHT
    val regular: Typeface = Typeface.createFromAsset(context.assets, "Inter-Regular.ttf")
    val bold: Typeface = Typeface.createFromAsset(context.assets, "Inter-SemiBold.ttf")

    fun dp(n: Number) = (n.toFloat() * context.resources.displayMetrics.density + .5f).toInt()

    fun shape(color: Int, radius: Number, outline: Int? = null, width: Number = 1) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
        if (outline != null) setStroke(dp(width), outline)
    }

    fun text(s: CharSequence, size: Number, color: Int = c.text, strong: Boolean = false, lines: Int = Int.MAX_VALUE) = TextView(context).apply {
        text = s
        textSize = size.toFloat()
        setTextColor(color)
        typeface = if (strong) bold else regular
        includeFontPadding = false
        setLineSpacing(0f, 1.18f)
        if (lines != Int.MAX_VALUE) { maxLines = lines; ellipsize = if (lines == 1) TextUtils.TruncateAt.MIDDLE else TextUtils.TruncateAt.END } // the end of a file's name says what it is
    }

    fun title(s: CharSequence) = text(s, 25, strong = true).apply { if (android.os.Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true }

    fun icon(id: Int, color: Int, size: Number = 20) = ImageView(context).apply {
        setImageResource(id)
        imageTintList = ColorStateList.valueOf(color)
        layoutParams = LinearLayout.LayoutParams(dp(size), dp(size))
    }

    /** An icon on its tinted square. */
    fun tile(id: Int, size: Number = 44, computer: Boolean = false) = FrameLayout(context).apply {
        background = shape(if (computer) c.okSoft else c.soft, size.toFloat() * .28f)
        addView(icon(id, if (computer) c.ok else c.accentText), FrameLayout.LayoutParams(dp(size.toFloat() * .48f), dp(size.toFloat() * .48f), Gravity.CENTER))
        layoutParams = LinearLayout.LayoutParams(dp(size), dp(size))
    }

    fun row(vararg views: View) = LinearLayout(context).apply {
        gravity = Gravity.CENTER_VERTICAL
        views.forEach(::addView)
    }

    fun column(vararg views: View) = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        views.forEach(::addView)
    }

    /** Icon, name, a line about it, and something at the end. */
    fun item(start: View, name: View, about: View?, end: View?) = row(
        start,
        column(name, *listOfNotNull(about?.top(4)).toTypedArray()).grow().sides(14, if (end == null) 0 else 12),
        *listOfNotNull(end).toTypedArray(),
    )

    fun button(label: CharSequence, main: Boolean = true, icon: Int? = null, size: Number = 16, height: Number = 54, does: () -> Unit) = row(
        *listOfNotNull(icon?.let { icon(it, if (main) c.onInk else c.text).sides(0, 8) }, text(label, size, if (main) c.onInk else c.text, true, 1)).toTypedArray(),
    ).apply {
        gravity = Gravity.CENTER
        minimumHeight = dp(height)
        pad(18, 4)
        background = if (main) shape(c.ink, 99) else shape(c.surface, 99, c.strong)
        tap(99, label, does)
    }

    /** Only an icon, with room for a finger around it. */
    fun press(id: Int, says: CharSequence, color: Int = c.muted, size: Number = 20, does: () -> Unit) = FrameLayout(context).apply {
        addView(icon(id, color), FrameLayout.LayoutParams(dp(size), dp(size), Gravity.CENTER))
        layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        tap(99, says, does)
    }

    fun bar(height: Number = 5) = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
        max = 1000
        progressDrawable = LayerDrawable(arrayOf(shape(c.strong, 99), ClipDrawable(shape(c.accent, 99), Gravity.START, ClipDrawable.HORIZONTAL))).apply {
            setId(0, android.R.id.background)
            setId(1, android.R.id.progress)
        }
        layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, dp(height))
    }

    fun field(hint: CharSequence, kind: Int) = EditText(context).apply {
        this.hint = hint
        contentDescription = hint
        inputType = kind
        textSize = 15f
        typeface = regular
        setTextColor(c.text)
        setHintTextColor(c.muted)
        background = null
        setPadding(0, dp(12), 0, dp(12))
    }

    fun line() = View(context).apply {
        setBackgroundColor(c.strong)
        layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, 1)
    }

    /** A yellow card that asks for something. */
    fun ask(title: CharSequence, vararg below: View) = column(text(title, 14.5, c.warn, true), *below).pad(18, 16).wide().apply { background = shape(c.warnBg, 18) }

    /** Makes a view a button: it shows the touch, and screen readers say what it is. */
    fun <V : View> V.tap(radius: Number, says: CharSequence? = null, does: () -> Unit): V = apply {
        foreground = RippleDrawable(ColorStateList.valueOf(c.active and 0x55FFFFFF), null, shape(-1, radius))
        isFocusable = true
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: android.view.accessibility.AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = android.widget.Button::class.java.name
            }
        }
        if (says != null) contentDescription = says
        setOnClickListener { does() }
    }

    fun <V : View> V.pad(sides: Number, top: Number, bottom: Number = top): V = apply { setPaddingRelative(dp(sides), dp(top), dp(sides), dp(bottom)) }
    fun <V : View> V.grow(): V = apply { layoutParams = LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f) }
    fun <V : View> V.wide(): V = apply { layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT) }
    fun <V : View> V.top(n: Number): V = margins { topMargin = dp(n) }
    fun <V : View> V.sides(start: Number, end: Number): V = margins { marginStart = dp(start); marginEnd = dp(end) }

    private fun <V : View> V.margins(set: ViewGroup.MarginLayoutParams.() -> Unit): V =
        apply { layoutParams = (layoutParams as? LinearLayout.LayoutParams ?: LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT)).apply(set) }
}

/** Changes a text only when it's another one, which saves the phone a new layout. */
fun TextView.say(s: CharSequence) { if (text.toString() != s.toString()) text = s }
var View.shown: Boolean
    get() = visibility == View.VISIBLE
    set(on) { visibility = if (on) View.VISIBLE else View.GONE }
