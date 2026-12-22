package io.github.ayasukaran.rread

import android.graphics.Bitmap
import android.net.Uri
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
    private fun capture(name: String) {
        if (InstrumentationRegistry.getArguments().getString("screenshots") != "yes") return
        val screenshot = compose.onRoot().captureToImage().asAndroidBitmap()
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
                assertEquals(0, JSONObject(db.syncLibrary(server, token)).getInt("received_bytes"))
            }
        } finally {
            root.deleteRecursively()
        }
    }
}
