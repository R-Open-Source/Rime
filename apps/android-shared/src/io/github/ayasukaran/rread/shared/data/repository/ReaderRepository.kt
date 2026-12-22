package io.github.ayasukaran.rread.shared.data.repository

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import io.github.ayasukaran.rread.shared.domain.model.*
import java.io.File
import java.io.InputStream
import java.nio.file.Files
import org.json.JSONArray
import org.json.JSONObject
import uniffi.rread_bridge.MobileLibrary

// Intentionally not a data class. Never put the token in display state or logs.
class Connection(val server: String, val token: String)

interface ReaderRepository : AutoCloseable {
    fun list(): List<Book>
    fun rename(book: Book, title: String)
    fun setTrashed(book: Book, trash: Boolean)
    fun importBook(uri: Uri): String
    fun read(book: Book, at: Anchor?, layout: Layout, previous: Reading?): Reading
    fun toggle(reading: Reading): List<Entry>
    fun resolve(book: Book, local: Boolean)
    fun config(uri: Uri): Connection
    fun sync(connection: Connection, book: Book?): String
    fun cover(book: Book): Bitmap?
}

class RustBooks(private val context: Context) : ReaderRepository {
    private val db = MobileLibrary(File(context.noBackupFilesDir, "library").absolutePath)
    private val resolver = context.contentResolver
    override fun list() = Book.parse(db.listShelf())
    override fun rename(book: Book, title: String) = db.renameBook(book.id, title)
    override fun setTrashed(book: Book, trash: Boolean) = db.setTrashed(book.id, trash)
    override fun close() = db.close()

    private fun stream(uri: Uri) = checkNotNull(resolver.openInputStream(uri)) { "无法打开所选文件" }

    private fun copy(name: String, source: () -> InputStream): String {
        val folder = Files.createTempDirectory(context.cacheDir.toPath(), "incoming-").toFile()
        return try {
            val file = File(folder, name)
            require(file.canonicalFile.parentFile == folder.canonicalFile) { "无效的文件名" }
            source().use { input ->
                file.outputStream().buffered().use { output -> input.copyTo(output, 64 * 1024) }
            }
            db.importBook(file.absolutePath)
        } finally {
            folder.deleteRecursively()
        }
    }

    override fun importBook(uri: Uri): String {
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: uri.lastPathSegment.orEmpty()
        val file = name.substringAfterLast('/').substringAfterLast('\\')
        require(file.substringAfterLast('.', "").lowercase() in listOf("txt", "epub", "cbz", "zip")) {
            "请选择 TXT、EPUB、CBZ 或图片 ZIP"
        }
        return copy(file) { stream(uri) }
    }

    private fun marks(id: String) = JSONArray(db.bookmarks(id)).mapArray {
        val mark = getJSONObject(it)
        Entry(Anchor.from(mark.getJSONObject("position")), mark.getString("label"))
    }

    override fun read(book: Book, at: Anchor?, layout: Layout, previous: Reading?): Reading {
        val page = Page.parse(db.page(book.id, at?.part, at?.offset ?: 0u, layout.columns, layout.rows))
        val cached = previous?.takeIf { it.book.id == book.id }
        val contents = cached?.contents ?: JSONArray(db.contents(book.id)).mapArray {
            val pair = getJSONArray(it)
            Entry(Anchor(pair.getInt(0).toUInt()), pair.getString(1), pair.optBoolean(2))
        }
        return Reading(book, page, contents, cached?.marks ?: marks(book.id))
    }

    override fun toggle(reading: Reading): List<Entry> {
        val page = reading.page
        val excerpt = page.body.lineSequence().firstOrNull()?.take(36).orEmpty()
        val label = if (page.image != null) "第 ${page.at.number} 页" else excerpt.ifBlank { page.label }
        val at = reading.pageBookmark?.at ?: page.at
        db.toggleBookmark(reading.book.id, at.part, at.offset, label)
        return marks(reading.book.id)
    }

    override fun resolve(book: Book, local: Boolean) = db.resolve(book.id, local)

    override fun config(uri: Uri): Connection {
        val buffer = ByteArray(16385)
        var used = 0
        stream(uri).use { input ->
            while (used < buffer.size) {
                val n = input.read(buffer, used, buffer.size - used)
                if (n < 0) break
                used += n
            }
        }
        require(used < buffer.size) { "请使用不超过 16 KiB 的同步配置" }
        val data = runCatching { JSONObject(String(buffer, 0, used, Charsets.UTF_8)) }
            .getOrElse { error("同步配置应为含有 server 和 token 的 JSON") }
        val server = data.optString("server")
        val url = Uri.parse(server)
        require(server.length in 1..260 && server.none(Char::isISOControl) && !url.host.isNullOrEmpty() &&
            url.userInfo == null && url.fragment == null && url.query == null &&
            (url.scheme == "https" || url.scheme == "http" && url.host in listOf("127.0.0.1", "localhost", "[::1]"))
        ) { "请填写有效的 HTTPS 服务地址" }
        val token = data.optString("token")
        require(token.length >= 32 && token.all { it.code in 33..126 }) { "同步令牌格式无效" }
        return Connection(server, token)
    }

    override fun sync(connection: Connection, book: Book?): String {
        if (book != null) {
            db.sendReading(connection.server, connection.token, book.id)
            return "阅读记录已同步"
        }
        val report = JSONObject(db.syncLibrary(connection.server, connection.token))
        if (report.optInt("shelf_conflicts") > 0) return "书名或删除状态已在其他设备更新，已保留服务器上的修改"
        return if (report.getInt("conflicts") > 0) "有两处进度，请打开书籍选择"
        else "已同步 · 上传 ${report.getInt("uploaded")} 本，下载 ${report.getInt("downloaded")} 本"
    }

    override fun cover(book: Book): Bitmap? {
        if (book.format == "txt") return null
        val bytes = db.cover(book.id) ?: return null
        return sampleBitmap(420, 640) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, it) }
    }
}

// Probe image dimensions before allocating pixels for user-supplied comic pages.
fun sampleBitmap(maxWidth: Int, maxHeight: Int, decode: (BitmapFactory.Options) -> Bitmap?): Bitmap? {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    decode(options)
    if (options.outWidth !in 1..32768 || options.outHeight !in 1..65536) return null
    while (options.outWidth / options.inSampleSize.coerceAtLeast(1) > maxWidth ||
        options.outHeight / options.inSampleSize.coerceAtLeast(1) > maxHeight) {
        options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
    }
    options.inJustDecodeBounds = false
    return decode(options)
}
