package io.github.ayasukaran.rread

import android.graphics.Bitmap
import android.net.Uri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import io.github.ayasukaran.rread.shared.ui.reader.Event
import io.github.ayasukaran.rread.shared.ui.reader.ReaderViewModel
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import io.github.ayasukaran.rread.shared.domain.model.Book
import io.github.ayasukaran.rread.shared.domain.model.Page
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import uniffi.rread_bridge.MobileLibrary
import java.io.File
import java.nio.file.Files

class ReaderJourney {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun waitFor(text: String) {
        compose.waitUntil(10000) {
            compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()
        }
    }
    private fun tap(text: String) {
        waitFor(text)
        compose.onAllNodesWithText(text, substring = true).onFirst().performClick()
    }
    private fun exact(text: String) {
        compose.waitUntil(10000) { compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(text).performClick()
    }
    private fun capture(name: String, dialog: Boolean = false) {
        if (InstrumentationRegistry.getArguments().getString("screenshots") != "yes") return
        val root = if (dialog) compose.onNode(isDialog()) else compose.onRoot()
        val screenshot = root.captureToImage().asAndroidBitmap()
        File(context.cacheDir, "test-$name.png").outputStream().use {
            screenshot.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    // Run the UI journey on an empty, disposable emulator.
    @Test
    fun readAndReopen() {
        waitFor("把想读的书带进来")
        compose.onNodeWithText("末班渡船").assertDoesNotExist()
        capture("empty")
        val input = File(context.cacheDir, "末班渡船.txt")
        try {
            val assets = InstrumentationRegistry.getInstrumentation().context.assets
            assets.open("last-ferry.txt").use { stream ->
                input.outputStream().use { stream.copyTo(it) }
            }
            compose.runOnIdle {
                ViewModelProvider(compose.activity)[ReaderViewModel::class.java]
                    .dispatch(Event.Selected(Uri.fromFile(input), false))
            }
            waitFor("开始阅读")
        } finally {
            input.delete()
        }
        capture("shelf")
        tap("开始阅读")
        waitFor("失物")
        tap("下一页")
        tap("目录")
        tap("靠岸")
        waitFor("明年春天")
        tap("书签")
        waitFor("已标")
        tap("夜间")
        waitFor("日间")
        capture("reading")
        tap("书架")
        waitFor("继续阅读")
        compose.activityRule.scenario.recreate()
        tap("继续阅读")
        waitFor("靠岸")
        waitFor("已标")
        tap("书架")
        waitFor("继续阅读")
        compose.onNodeWithTag("resume-more").performClick()
        waitFor("重命名")
        capture("actions", dialog = true)
        exact("重命名")
        waitFor("修改书名")
        compose.onNode(hasSetTextAction()).performTextReplacement("  ")
        compose.onNodeWithText("保存").assertIsNotEnabled()
        compose.onNode(hasSetTextAction()).performTextReplacement("《晚班渡船》 校对版")
        capture("rename", dialog = true)
        exact("保存")
        waitFor("书名已更新")
        compose.onNodeWithTag("resume-more").performClick()
        exact("重命名")
        tap("提取书名")
        exact("保存")
        waitFor("书名已更新")
        compose.onAllNodesWithText("晚班渡船").onFirst().assertExists()
        compose.onNodeWithText("继续阅读", substring = true).performTouchInput { longClick() }
        exact("删除")
        exact("取消")
        waitFor("继续阅读")
        val id = compose.runOnIdle {
            ViewModelProvider(compose.activity)[ReaderViewModel::class.java].state.value.books.single().id
        }
        compose.onNodeWithTag("more-$id").performClick()
        exact("删除")
        exact("移至最近删除")
        waitFor("已移至最近删除")
        compose.onNodeWithTag("resume-more").assertDoesNotExist()
        capture("removed")
        exact("撤销")
        waitFor("已恢复到书架")
        compose.onNodeWithTag("resume-more").performClick()
        exact("删除")
        exact("移至最近删除")
        waitFor("已移至最近删除")
        compose.activityRule.scenario.recreate()
        exact("最近删除")
        waitFor("1 个书签")
        capture("trash")
        exact("恢复")
        waitFor("已恢复到书架")
        compose.onAllNodesWithText("晚班渡船").onFirst().assertExists()
        tap("继续阅读")
        waitFor("靠岸")
        waitFor("已标")
    }

    // The optional config is provisioned into an isolated emulator's private cache.
    @Test
    fun roundTripWithDesktop() {
        val config = File(context.cacheDir, "integration.json")
        assumeTrue(config.isFile)
        val cfg = JSONObject(config.readText())
        val server = cfg.getString("server")
        val token = cfg.getString("token")
        val root = Files.createTempDirectory(context.cacheDir.toPath(), "phone-sync-").toFile()
        try {
            MobileLibrary(root.absolutePath).use { db ->
                db.syncLibrary(server, token)
                val books = Book.parse(db.listBooks())
                val book = books.first { it.title == "末班渡船" }
                val page = Page.parse(db.page(book.id, 1u, 0u, 36u, 15u))
                assertTrue(page.body.contains("船到河心"))
                db.toggleBookmark(book.id, 1u, 0u, "来自手机的书签")
                db.sendReading(server, token, book.id)
                val comic = books.first { it.comic && it.title == "test" }
                val cover = db.cover(comic.id)
                assertTrue(cover != null && cover.size > 500)
                db.renameBook(book.id, "渡船手记")
                db.setTrashed(book.id, true)
                val removal = JSONObject(db.syncLibrary(server, token))
                assertEquals(0, removal.getInt("received_bytes"))
                assertEquals(0, removal.getInt("sent_bytes"))
                assertTrue(Book.parse(db.listBooks()).none { it.id == book.id })
                // A new device fetches the active comic, but only the metadata
                // of the removed novel. Restore it without the original phone.
                MobileLibrary(File(root, "second").absolutePath).use { other ->
                    assertEquals(1, JSONObject(other.syncLibrary(server, token)).getInt("downloaded"))
                    val remote = Book.parse(other.listShelf()).single { it.trashed }
                    assertTrue(remote.cloudOnly)
                    assertEquals("渡船手记", remote.title)
                    other.setTrashed(remote.id, false)
                    assertEquals(1, JSONObject(other.syncLibrary(server, token)).getInt("downloaded"))
                    val restored = Book.parse(other.listBooks()).single { it.id == book.id }
                    assertEquals(1, restored.position.part.toInt())
                    assertEquals(1, restored.marks)
                    assertEquals("渡船手记", restored.title)
                    other.renameBook(book.id, book.title)
                    assertEquals(0, JSONObject(other.syncLibrary(server, token)).getInt("sent_bytes"))
                }
                assertEquals(0, JSONObject(db.syncLibrary(server, token)).getInt("received_bytes"))
                assertEquals(book.title, Book.parse(db.listBooks()).single { it.id == book.id }.title)
            }
        } finally {
            root.deleteRecursively()
        }
    }

    // Run this test with separate, empty app storage and a test-only sync file.
    @Test
    fun refreshOnResume() {
        val config = File(context.cacheDir, "integration.json")
        assumeTrue(config.isFile)
        val cfg = JSONObject(config.readText())
        val server = cfg.getString("server")
        val token = cfg.getString("token")
        val model = compose.runOnIdle { ViewModelProvider(compose.activity)[ReaderViewModel::class.java] }
        compose.waitUntil(10000) { !model.state.value.busy }
        assumeTrue(model.state.value.books.isEmpty())
        compose.runOnIdle { model.dispatch(Event.Selected(Uri.fromFile(config), true)) }
        exact("确认同步")
        waitFor("末班渡船")
        val book = model.state.value.books.single { it.title == "末班渡船" }
        val root = Files.createTempDirectory(context.cacheDir.toPath(), "second-client-").toFile()
        try {
            MobileLibrary(root.absolutePath).use { second ->
                second.syncLibrary(server, token)
                compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
                second.renameBook(book.id, "外出的渡船")
                second.syncLibrary(server, token)
                compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
                waitFor("外出的渡船")
                compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
                second.setTrashed(book.id, true)
                second.syncLibrary(server, token)
                compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
                compose.waitUntil(10000) {
                    model.state.value.books.any { it.id == book.id && it.trashed }
                }
                compose.onAllNodesWithText("外出的渡船").assertCountEquals(0)
                exact("最近删除")
                waitFor("外出的渡船")
                exact("恢复")
                waitFor("继续阅读")
                compose.waitUntil(10000) { !model.state.value.syncing && !model.state.value.busy }
                second.syncLibrary(server, token)
                assertTrue(Book.parse(second.listBooks()).any { it.id == book.id })
                second.renameBook(book.id, book.title)
                second.syncLibrary(server, token)
            }
        } finally {
            root.deleteRecursively()
        }
    }
}
