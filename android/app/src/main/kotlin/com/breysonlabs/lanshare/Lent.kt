package com.breysonlabs.lanshare

import android.content.ActivityNotFoundException
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.os.ParcelFileDescriptor
import android.os.ProxyFileDescriptorCallback
import android.os.SystemClock
import android.os.storage.StorageManager
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.OsConstants
import com.breysonlabs.lanshare.core.Seeker
import com.breysonlabs.lanshare.core.Source
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * Lets another app, such as VLC, open a file that is on another device. To that app it looks like a file on this phone;
 * each part is fetched when it's read.
 */
class Lent : ContentProvider() {
    private class File(val name: String, val source: Source)

    override fun onCreate() = true
    private fun file(uri: Uri) = files[uri.pathSegments.firstOrNull()] ?: throw FileNotFoundException()

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw FileNotFoundException("only for reading")
        val seeker = Seeker(file(uri).source)
        val thread = HandlerThread("lent").apply { start() }
        open.incrementAndGet()
        val reads = object : ProxyFileDescriptorCallback() {
            override fun onGetSize() = seeker.size
            override fun onRead(offset: Long, size: Int, data: ByteArray) = try {
                seeker.read(offset, data, 0, size).coerceAtLeast(0)
            } catch (_: IOException) {
                throw ErrnoException("read", OsConstants.EIO)
            }

            override fun onRelease() {
                seeker.close()
                open.decrementAndGet()
                thread.quitSafely()
                Hub.changed()
            }
        }
        return context!!.getSystemService(StorageManager::class.java).openProxyFileDescriptor(ParcelFileDescriptor.MODE_READ_ONLY, reads, Handler(thread.looper))
    }

    override fun getType(uri: Uri) = file(uri).source.type
    override fun query(uri: Uri, columns: Array<out String>?, where: String?, values: Array<out String>?, order: String?): Cursor {
        val f = file(uri)
        val all = columns ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(all).apply { addRow(all.map { when (it) { OpenableColumns.DISPLAY_NAME -> f.name; OpenableColumns.SIZE -> f.source.size; else -> null } }) }
    }

    override fun insert(uri: Uri, values: ContentValues?) = null
    override fun update(uri: Uri, values: ContentValues?, where: String?, all: Array<out String>?) = 0
    override fun delete(uri: Uri, where: String?, all: Array<out String>?) = 0

    companion object {
        private val files = ConcurrentHashMap<String, File>()
        private val open = AtomicInteger()
        @Volatile private var asked = -60_000L

        /** The other app reads through this one, so this one has to stay. It gets a moment to start. */
        val going get() = open.get() > 0 || SystemClock.elapsedRealtime() - asked < 20_000

        /** Opens it in whatever app the person picks. */
        fun open(from: Context, item: Item) {
            val id = java.util.UUID.randomUUID().toString()
            files[id] = File(item.name, item.source() ?: return)
            asked = SystemClock.elapsedRealtime()
            view(from, Uri.Builder().scheme("content").authority("${from.packageName}.lent").appendPath(id).appendPath(item.name).build(), item.type)
            Hub.changed()
            Hub.main.postDelayed(Hub::changed, 21_000)
        }

        fun view(from: Context, uri: Uri, type: String) = try {
            from.startActivity(Intent.createChooser(Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))
        } catch (_: ActivityNotFoundException) {
            Hub.tell(from.getString(R.string.no_app))
        }
    }
}
