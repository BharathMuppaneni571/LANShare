package com.breysonlabs.lanshare

import android.content.ContentResolver
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import com.breysonlabs.lanshare.core.Source
import java.io.EOFException
import java.io.IOException
import java.io.InputStream

/** A file that the person let the app read. */
class PhoneFile(private val resolver: ContentResolver, private val uri: Uri, override val size: Long, override val type: String) : Source {
    override fun open(from: Long): InputStream {
        val input = try {
            ParcelFileDescriptor.AutoCloseInputStream(resolver.openFileDescriptor(uri, "r") ?: throw IOException("can't open it"))
        } catch (e: RuntimeException) { // the permission is gone, or the app that holds the file has a problem
            throw IOException(e)
        }
        try {
            input.channel.position(from)
        } catch (_: IOException) { // it comes through a pipe, which only goes forward
            var left = from
            while (left > 0) {
                val n = input.skip(left)
                if (n <= 0) { input.close(); throw EOFException() }
                left -= n
            }
        }
        return input
    }
}

/** What was picked, and every file in it by its path. */
class Found(val pick: Pick, val files: Map<String, Source>)

/** Reads names and sizes, not the files. Takes a moment for a big folder. Throws an IOException when it's not there any more. */
class PhoneFiles(private val resolver: ContentResolver) {
    private class Entry(val id: String, val name: String, val type: String, val size: Long?)

    fun folder(tree: Uri): Found {
        val root = DocumentsContract.getTreeDocumentId(tree)
        val title = list(DocumentsContract.buildDocumentUriUsingTree(tree, root)).firstOrNull()?.name ?: throw IOException("gone")
        val files = LinkedHashMap<String, Source>()
        val todo = ArrayDeque(listOf(root to ""))
        while (todo.isNotEmpty()) {
            val (folder, path) = todo.removeFirst()
            for (e in list(DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder)).sortedBy { it.name.lowercase() }) {
                if (e.name.startsWith(".")) continue // hidden, like the thumbnails that gallery apps keep
                if (e.type == Document.MIME_TYPE_DIR) todo += e.id to "$path${e.name}/"
                else if (e.size != null) files[path + e.name] = PhoneFile(resolver, DocumentsContract.buildDocumentUriUsingTree(tree, e.id), e.size, e.type)
            }
        }
        return Found(Pick(title, true, listOf(tree.toString()), "", files.size, files.values.sumOf { it.size }), files)
    }

    /** `titled` makes a title for more than one file. */
    fun files(uris: List<Uri>, titled: (Int) -> String): Found {
        val files = LinkedHashMap<String, Source>()
        for (uri in uris) {
            val e = try { list(uri).firstOrNull() } catch (_: IOException) { null } ?: continue
            val (stem, end) = e.name.substringBeforeLast('.') to e.name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
            val name = generateSequence(1) { it + 1 }.map { if (it == 1) e.name else "$stem ($it)$end" }.first { it !in files } // two folders can hold the same name
            files[name] = PhoneFile(resolver, uri, e.size ?: continue, e.type)
        }
        if (files.isEmpty()) throw IOException("gone")
        val (name, file) = files.entries.first()
        return Found(Pick(if (files.size == 1) name else titled(files.size), false, uris.map(Uri::toString), file.type, files.size, files.values.sumOf { it.size }), files)
    }

    private fun list(uri: Uri): List<Entry> = try {
        resolver.query(uri, arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE), null, null, null)?.use { c ->
            List(c.count) {
                c.moveToPosition(it)
                val name = c.getString(1)?.replace('/', '_')?.ifBlank { null }
                Entry(c.getString(0), name ?: "?", c.getString(2) ?: "application/octet-stream", if (c.isNull(3) || name == null) null else c.getLong(3))
            }
        } ?: throw IOException("no answer")
    } catch (e: RuntimeException) { // no permission any more, or it was deleted
        throw IOException(e)
    }
}
