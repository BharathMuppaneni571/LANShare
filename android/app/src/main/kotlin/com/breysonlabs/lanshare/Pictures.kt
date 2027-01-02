package com.breysonlabs.lanshare

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.util.LruCache
import android.widget.ImageView
import java.io.ByteArrayInputStream
import java.io.IOException
import java.util.Collections
import java.util.concurrent.LinkedBlockingDeque
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** Small pictures of photos and films for the lists, and whole photos. */
object Pictures {
    private val kept = object : LruCache<String, Bitmap>(24 * 1024 * 1024) { override fun sizeOf(key: String, value: Bitmap) = value.byteCount }
    private val none = Collections.synchronizedSet(HashSet<String>())

    /** What was asked last comes first: that's what is on the screen. */
    private val queue = object : LinkedBlockingDeque<Runnable>() { override fun offer(e: Runnable) = offerFirst(e) }
    private val workers = ThreadPoolExecutor(3, 3, 5, TimeUnit.SECONDS, queue)

    /** Puts the picture on `to` when it's there, unless that shows something else by then. */
    fun small(item: Item, to: ImageView, shown: () -> Unit) {
        to.tag = item.key
        val now = kept[item.key]
        if (now != null) { to.setImageBitmap(now); return shown() }
        if (item.key in none || !item.film && !item.photo) return
        workers.execute {
            if (to.tag != item.key) return@execute // scrolled past
            val server = Hub.server ?: return@execute
            val made = server.thumb(item.place, item.path)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
                ?: if (item.photo && item.size < 15_000_000) try { photo(item, 160) } catch (_: IOException) { null } else null
            if (made == null) { none += item.key; return@execute }
            kept.put(item.key, made)
            Hub.main.post { if (to.tag == item.key) { to.setImageBitmap(made); shown() } }
        }
    }

    /** With about `side` pixels at least, the way up that it was taken. Null if it isn't a picture after all. */
    fun photo(item: Item, side: Int): Bitmap? {
        val data = (item.source() ?: throw IOException("nowhere")).open(0).use { it.readBytes() }
        val how = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, how)
        how.inSampleSize = 1
        while (minOf(how.outWidth, how.outHeight) / (how.inSampleSize * 2) >= side) how.inSampleSize *= 2
        how.inJustDecodeBounds = false
        val made = BitmapFactory.decodeByteArray(data, 0, data.size, how) ?: return null
        val turn = when (try { ExifInterface(ByteArrayInputStream(data)).getAttributeInt(ExifInterface.TAG_ORIENTATION, 0) } catch (_: IOException) { 0 }) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90f
            ExifInterface.ORIENTATION_ROTATE_180 -> 180f
            ExifInterface.ORIENTATION_ROTATE_270 -> 270f
            else -> return made
        }
        return Bitmap.createBitmap(made, 0, 0, made.width, made.height, Matrix().apply { postRotate(turn) }, true)
    }
}
