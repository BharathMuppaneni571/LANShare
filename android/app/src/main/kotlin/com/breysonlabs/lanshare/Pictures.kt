package com.breysonlabs.lanshare

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.os.Build
import android.util.LruCache
import android.widget.ImageView
import java.io.IOException
import java.nio.ByteBuffer
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.LinkedBlockingDeque
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** Small pictures of photos and films for the lists, and whole photos. */
object Pictures {
    private val kept = object : LruCache<String, Bitmap>(24 * 1024 * 1024) { override fun sizeOf(key: String, value: Bitmap) = value.byteCount }
    private val none = Collections.synchronizedSet(HashSet<String>())

    /** What each row shows now; rows are used again while a list scrolls. */
    private val wanted = Collections.synchronizedMap(WeakHashMap<ImageView, String>())

    /** What was asked last comes first: that's what is on the screen. */
    private val queue = object : LinkedBlockingDeque<Runnable>() { override fun offer(e: Runnable) = offerFirst(e) }
    private val workers = ThreadPoolExecutor(3, 3, 5, TimeUnit.SECONDS, queue)

    fun nothing(on: ImageView) { wanted.remove(on) }

    /** Puts the picture on `to` when it's there, unless that shows something else by then. */
    fun small(item: Item, to: ImageView, shown: () -> Unit) {
        wanted[to] = item.key
        val now = kept[item.key]
        if (now != null) { to.setImageBitmap(now); return shown() }
        if (item.key in none || !item.film && !item.photo) return
        workers.execute { if (wanted[to] == item.key) fetch(item) { Hub.main.post { if (wanted[to] == item.key) { to.setImageBitmap(it); shown() } } } } // otherwise it was scrolled past
    }

    private fun fetch(item: Item, done: (Bitmap) -> Unit) {
        val made = Hub.server?.thumb(item.place, item.path)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
            ?: if (item.photo && item.size < 15_000_000) try { photo(item, 160) } catch (_: IOException) { null } else null
        if (made == null) { none += item.key; return }
        kept.put(item.key, made)
        done(made)
    }

    /** With about `side` pixels at least. From Android 9 on, also the way up that it was taken. */
    fun photo(item: Item, side: Int): Bitmap {
        val data = (item.source() ?: throw IOException("nowhere")).open(0).use { it.readBytes() }
        if (Build.VERSION.SDK_INT >= 28) return ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(data))) { d, about, _ ->
            d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            d.setTargetSampleSize((minOf(about.size.width, about.size.height) / side).coerceAtLeast(1))
        }
        val how = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, how)
        how.inSampleSize = 1
        while (minOf(how.outWidth, how.outHeight) / (how.inSampleSize * 2) >= side) how.inSampleSize *= 2
        how.inJustDecodeBounds = false
        return BitmapFactory.decodeByteArray(data, 0, data.size, how) ?: throw IOException("that isn't a picture")
    }
}
