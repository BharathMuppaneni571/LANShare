package com.breysonlabs.lanshare

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.view.SurfaceHolder
import com.breysonlabs.lanshare.core.Place
import com.breysonlabs.lanshare.core.Remote
import com.breysonlabs.lanshare.core.Seeker
import java.io.IOException

/** A file in a list that can be gone through with "next". */
class Item(val place: Place, val path: String, val size: Long) {
    val name get() = path.substringAfterLast('/')
    val type = typeOf(path)
    val film get() = type.startsWith("video/")
    val song get() = type.startsWith("audio/")
    val photo get() = type.startsWith("image/")

    /** The share's name rather than its number, which is another one each time. */
    val key get() = "${place.name}/$path"
    fun source() = Hub.server?.let { Remote(it, place, path, size, type) }
}

/** What is open on the player's screen. Music goes on without the screen, also with the window closed. On the main thread only. */
object Player {
    private lateinit var app: Context
    private val sound by lazy { app.getSystemService(AudioManager::class.java) }
    private var list = emptyList<Item>()
    private var index = 0
    val item get() = list.getOrNull(index)
    val next get() = list.drop(index + 1)
    val hasBefore get() = index > 0

    private var media: MediaPlayer? = null
    private var screen: SurfaceHolder? = null

    /** Is it ready to play, and did it turn out that this phone can't? */
    var ready = false
        private set
    var failed = false
        private set
    var wide = 16
        private set
    var high = 9
        private set
    val plays get() = ready && media?.isPlaying == true
    val at get() = if (ready) media?.currentPosition ?: 0 else 0
    val length get() = if (ready) (media?.duration ?: 0).coerceAtLeast(0) else 0
    val goesOn get() = item?.song == true && (plays || !ready && !failed)

    fun start(app: Context) { this.app = app }

    fun open(all: List<Item>, which: Item) {
        list = all
        go(all.indexOf(which))
    }

    fun step(by: Int) { if (index + by in list.indices) go(index + by) }
    fun pick(which: Item) = go(list.indexOf(which))

    private fun go(to: Int) {
        release()
        index = to
        val it = item ?: return
        Hub.changed()
        if (!it.film && !it.song) return
        val seeker = Seeker(it.source() ?: return)
        media = MediaPlayer().apply {
            setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(if (it.film) AudioAttributes.CONTENT_TYPE_MOVIE else AudioAttributes.CONTENT_TYPE_MUSIC).build())
            setOnPreparedListener { m ->
                ready = true
                Hub.store.stopped(it.key)?.let { (at, _) -> if (at * 1000 < m.duration) m.seekTo(at * 1000, MediaPlayer.SEEK_CLOSEST_SYNC) }
                resume()
            }
            setOnVideoSizeChangedListener { _, w, h -> if (w > 0 && h > 0) { wide = w; high = h; Hub.changed() } }
            setOnCompletionListener { _ ->
                Hub.store.keepStop(it.key, 0, 0)
                if (index + 1 in list.indices && list[index + 1].let { n -> n.film || n.song }) step(1) else Hub.changed()
            }
            setOnErrorListener { _, _, _ ->
                release()
                failed = true
                Hub.changed()
                true
            }
            try {
                setDataSource(object : MediaDataSource() {
                    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int) = seeker.read(position, buffer, offset, size)
                    override fun getSize() = seeker.size
                    override fun close() = seeker.close()
                })
                if (it.film) screen?.let(::setDisplay)
                prepareAsync()
            } catch (_: IOException) {
                failed = true
            }
        }
    }

    /** The picture goes here; null when the screen is gone. */
    fun show(on: SurfaceHolder?) {
        screen = on
        if (item?.film == true) try { media?.setDisplay(on) } catch (_: IllegalStateException) { /* it's just ending */ }
    }

    // ---- playing ----

    private val focus by lazy {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
            .setOnAudioFocusChangeListener { if (it == AudioManager.AUDIOFOCUS_LOSS || it == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) pause() } // a call, or another player
            .build()
    }

    /** The headphones were pulled out: don't go on through the speaker. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = pause()
    }
    private var listens = false

    fun resume() {
        if (!ready || sound.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return Hub.changed()
        if (!listens) { app.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)); listens = true }
        media?.start()
        Hub.changed()
    }

    fun pause() {
        if (plays) media?.pause()
        keep()
        Hub.changed()
    }

    fun toggle() = if (plays) pause() else resume()

    fun seek(to: Int) {
        if (ready) media?.seekTo(to.coerceIn(0, length).toLong(), MediaPlayer.SEEK_CLOSEST_SYNC)
        Hub.changed()
    }

    /** Where it is, so that it goes on from there the next time. Songs start at their beginning. */
    fun keep() {
        val it = item ?: return
        if (ready && it.film && length > 0) Hub.store.keepStop(it.key, at / 1000L, length / 1000L)
    }

    /** The player's screen was closed. */
    fun left() { if (item?.song != true) close() }

    fun close() {
        release()
        list = emptyList()
        index = 0
        sound.abandonAudioFocusRequest(focus)
        if (listens) { app.unregisterReceiver(unplugged); listens = false }
        Hub.changed()
    }

    private fun release() {
        keep()
        ready = false
        failed = false
        wide = 16
        high = 9
        media?.let { m -> Hub.work.execute { m.release() } } // waits for the network now and then
        media = null
    }
}
