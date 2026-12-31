package io.github.ayasukaran.rread

import android.graphics.Bitmap
import android.net.Uri
import androidx.lifecycle.ViewModelProvider
import io.github.ayasukaran.rread.shared.domain.model.Layout
import io.github.ayasukaran.rread.shared.ui.reader.Event
import io.github.ayasukaran.rread.shared.ui.reader.ReaderViewModel
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import java.io.File

class ReaderJourney {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun waitFor(text: String) {
        compose.waitUntil(10000) {
            compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()
        }
    }
    private fun tap(text: String) {
        val target = hasText(text, substring = true) and isEnabled() and hasClickAction()
        compose.waitUntil(10000) { compose.onAllNodes(target).fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodes(target).onFirst().performClick()
    }
    private fun exact(text: String) {
        compose.waitUntil(10000) { compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(text).performClick()
    }
    private val arguments get() = InstrumentationRegistry.getArguments()
    private val screenshots get() = arguments.getString("screenshots") == "yes"

    private fun capture(name: String, dialog: Boolean = false) {
        if (!screenshots) return
        val root = if (dialog) compose.onNode(isDialog()) else compose.onRoot()
        val screenshot = root.captureToImage().asAndroidBitmap()
        File(context.cacheDir, "test-${BuildConfig.FLAVOR}-$name.png").outputStream().use {
            screenshot.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    private fun checkEdition() {
        if (BuildConfig.FLAVOR == "online") {
            exact("登录")
            waitFor("服务器直连")
            waitFor("查看服务器指纹")
            compose.onNodeWithText("设备配对").assertExists()
            compose.onNodeWithText("密码").assertDoesNotExist()
            compose.onNodeWithText("开启同步").assertDoesNotExist()
            compose.onNodeWithText("扫码").assertExists()
            compose.onNodeWithText("粘贴链接").assertExists()
            capture("account")
            compose.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement(
                "route://example.org#sha256=" + "ab".repeat(32))
            exact("核对链接")
            waitFor("route://example.org:8788")
            compose.onNodeWithText("确认并查看授权").assertExists()
            compose.onNodeWithText("密码").assertDoesNotExist()
            exact("返回")
            waitFor("服务器直连")
            exact("返回书架")
        } else {
            compose.onNodeWithText("登录").assertDoesNotExist()
            compose.onNodeWithText("同步").assertDoesNotExist()
        }
        compose.onNodeWithText("更新").assertExists()
        if (screenshots) {
            exact("更新")
            val edition = if (BuildConfig.FLAVOR == "online") "Online" else "Offline"
            waitFor("$edition · v${BuildConfig.VERSION_NAME}")
            waitFor("每天自动检查")
            capture("updates", dialog = true)
            exact("关闭")
        }
    }

    // The CI runner installs the other flavor over a completed journey.
    // Do not import or re-create any data during either in-place switch.
    private fun verifyExistingShelf() {
        waitFor("晚班渡船")
        checkEdition()
        waitFor("晚班渡船")
        val book = compose.runOnIdle {
            ViewModelProvider(compose.activity)[ReaderViewModel::class.java].state.value.books.single()
        }
        assertEquals(arguments.getString("originalDigest"), book.id)
        assertEquals("晚班渡船", book.title)
        assertEquals(3, book.position.number)
        assertEquals(1, book.marks)
        assertFalse(book.trashed || book.cloudOnly)
        capture("retained")
        compose.onNodeWithTag("book-${book.id}").performClick()
        waitFor("靠岸")
        waitFor("明年春天")
        waitFor("已标")
        capture("resumed")
    }

    @Test
    fun readAndReopen() {
        if (arguments.getString("verifyInstalledShelf") == "yes") return verifyExistingShelf()
        waitFor("把想读的书带进来")
        compose.onNodeWithText("末班渡船").assertDoesNotExist()
        capture("empty")
        checkEdition()
        val input = File(context.cacheDir, "末班渡船.txt")
        try {
            val assets = InstrumentationRegistry.getInstrumentation().context.assets
            assets.open("last-ferry.txt").use { stream ->
                input.outputStream().use { stream.copyTo(it) }
            }
            compose.runOnIdle {
                ViewModelProvider(compose.activity)[ReaderViewModel::class.java]
                    .dispatch(Event.Selected(Uri.fromFile(input)))
            }
            waitFor("末班渡船")
        } finally {
            input.delete()
        }
        val id = compose.runOnIdle {
            ViewModelProvider(compose.activity)[ReaderViewModel::class.java].state.value.books.single().id
        }
        fun waitForBook() {
            compose.waitUntil(10000) {
                compose.onAllNodesWithTag("book-$id").fetchSemanticsNodes().size == 1
            }
            compose.onNodeWithText("上次阅读", substring = true).assertDoesNotExist()
            compose.onNodeWithText("最近添加", substring = true).assertDoesNotExist()
        }
        fun openBook() {
            waitForBook()
            compose.onNodeWithTag("book-$id").performClick()
        }
        waitForBook()
        capture("shelf")
        openBook()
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
        waitForBook()
        compose.activityRule.scenario.recreate()
        openBook()
        waitFor("靠岸")
        waitFor("已标")
        // Dispatch on one UI turn so that both actions are guaranteed to occur
        // before the IO result, even on a very fast emulator.
        val model = compose.runOnIdle { ViewModelProvider(compose.activity)[ReaderViewModel::class.java] }
        compose.waitUntil(10000) { !model.state.value.busy }
        val chapter = compose.runOnIdle {
            val reading = requireNotNull(model.state.value.reading)
            model.dispatch(Event.Jump(requireNotNull(reading.page.previous)))
            assertTrue(model.state.value.busy)
            model.dispatch(Event.Panel)
            reading.page.at
        }
        compose.waitUntil(10000) { !model.state.value.busy }
        assertTrue("A completed page turn hid the outline", model.state.value.panel)
        waitFor("靠岸")
        compose.runOnIdle {
            model.dispatch(Event.Resize(Layout(17u, 8u)))
            assertTrue(model.state.value.busy)
            model.dispatch(Event.Jump(chapter))
        }
        compose.waitUntil(10000) { !model.state.value.busy && model.state.value.reading?.page?.at == chapter }
        assertFalse(model.state.value.panel)
        waitFor("已标")
        tap("书架")
        waitForBook()
        compose.onNodeWithTag("more-$id").performClick()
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
        compose.onNodeWithTag("more-$id").performClick()
        exact("重命名")
        tap("提取书名")
        exact("保存")
        waitFor("书名已更新")
        compose.onAllNodesWithText("晚班渡船").onFirst().assertExists()
        compose.onNodeWithTag("book-$id").performTouchInput { longClick() }
        exact("删除")
        exact("取消")
        waitForBook()
        compose.onNodeWithTag("more-$id").performClick()
        exact("删除")
        exact("移至最近删除")
        waitFor("已移至最近删除")
        compose.onNodeWithTag("more-$id").assertDoesNotExist()
        capture("removed")
        exact("撤销")
        waitFor("已恢复到书架")
        compose.onNodeWithTag("more-$id").performClick()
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
        openBook()
        waitFor("靠岸")
        waitFor("已标")
    }
}
