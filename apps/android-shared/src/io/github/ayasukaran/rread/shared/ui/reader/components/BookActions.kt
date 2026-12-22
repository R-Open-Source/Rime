package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import io.github.ayasukaran.rread.shared.domain.model.Book

@Composable
internal fun More(book: Book, hero: Boolean, modifier: Modifier, manage: (Book) -> Unit) {
    val tint = if (hero) Color.White else LocalPalette.current.secondary
    val spatial = SpatialWindow.current
    Box(
        modifier.size(if (spatial) 58.dp else 44.dp)
            .testTag(if (hero) "resume-more" else "more-${book.id}")
            .semantics { contentDescription = "管理 ${book.title}" }
            .clip(CircleShape).readableTarget { manage(book) },
        contentAlignment = Alignment.Center
    ) {
        Canvas(Modifier.size(if (spatial) 44.dp else 32.dp)) {
            if (hero) drawCircle(Color.Black.copy(alpha = .38f))
            for (i in -1..1) drawCircle(tint, size.width * .054f,
                center = center + Offset(i * size.width * .193f, 0f))
        }
    }
}

private enum class Step { Menu, Rename, Remove }

@Composable
internal fun BookActions(book: Book, onDismiss: () -> Unit, dispatch: (Event) -> Unit) {
    val colors = LocalPalette.current
    val spatial = SpatialWindow.current
    var step by rememberSaveable(book.id) { mutableStateOf(Step.Menu) }
    fun apply(event: Event) {
        onDismiss()
        dispatch(event)
    }
    BookDialog(onDismiss) {
        Column(
            Modifier.widthIn(max = if (spatial) 550.dp else 420.dp).fillMaxWidth()
                .clip(RoundedCornerShape(if (spatial) 28.dp else 22.dp))
                .background(colors.background).pointerInput(Unit) { detectTapGestures {} }
                .verticalScroll(rememberScrollState()).padding(if (spatial) 32.dp else 22.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            when (step) {
                Step.Menu -> {
                    Label(book.title, size = 20, strong = true, lines = 3)
                    Label("${book.format.uppercase()}  ·  ${book.status}", color = colors.secondary, size = 14)
                    Spacer(Modifier.fillMaxWidth().height(1.dp).background(colors.secondary.copy(alpha = .16f)))
                    ActionRow("重命名", remove = false) { step = Step.Rename }
                    ActionRow("删除", remove = true) { step = Step.Remove }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        Command("取消", onClick = onDismiss)
                    }
                }
                Step.Rename -> {
                    Label("修改书名", size = 20, strong = true)
                    var name by rememberSaveable(book.id, stateSaver = TextFieldValue.Saver) {
                        mutableStateOf(TextFieldValue(book.title, TextRange(0, book.title.length)))
                    }
                    val title = name.text.trim()
                    val valid = title.codePointCount(0, title.length) in 1..250 && title.none(Char::isISOControl)
                    fun save() { if (valid) apply(Event.Rename(book, title)) }
                    NameInput(name, { name = it }, ::save)
                    val suggestion = book.title.substringAfter('《', "").substringBefore('》', "").trim()
                    if (suggestion.isNotEmpty() && title != suggestion) {
                        Label("提取书名「$suggestion」",
                            Modifier.fillMaxWidth().readableTarget {
                                name = TextFieldValue(suggestion, TextRange(suggestion.length))
                            }.padding(vertical = 10.dp), size = 15, color = colors.accent, lines = 2)
                    }
                    Label(if (valid) "书名会随书库同步，原文件名不变。" else "请输入 1 至 250 个字符。",
                        size = 14, color = colors.secondary, lines = 2)
                    ConfirmActions("保存", valid, onDismiss, ::save)
                }
                Step.Remove -> {
                    Label("移至最近删除？", size = 20, strong = true)
                    Label(book.title, size = 16, strong = true, lines = 3)
                    Label("同步后，所有设备都会从书架移除这本书。可在「最近删除」中恢复书籍、进度和书签。源文件不受影响。",
                        size = 15, color = colors.secondary, lines = 8)
                    ConfirmActions("移至最近删除", true, onDismiss) { apply(Event.SetTrashed(book, true)) }
                }
            }
        }
    }
}

@Composable
private fun ConfirmActions(label: String, enabled: Boolean, cancel: () -> Unit, confirm: () -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.End)) {
        Command("取消", onClick = cancel)
        Command(label, true, enabled, confirm)
    }
}

@Composable
private fun ActionRow(text: String, remove: Boolean, onClick: () -> Unit) {
    val colors = LocalPalette.current
    val tint = if (!remove) colors.ink else if (colors == night) Color(0xFFFF9397) else Color(0xFFBC303C) // design-style: fixed-figma-color desktop/src/ui/manage_book.rs
    val spatial = SpatialWindow.current
    Row(Modifier.fillMaxWidth().height(if (spatial) 62.dp else 48.dp)
        .clip(RoundedCornerShape(12.dp)).readableTarget(onClick).padding(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(if (spatial) 26.dp else 21.dp)) {
            val scale = size.width / 24f
            fun line(x1: Int, y1: Int, x2: Int, y2: Int) =
                drawLine(tint, Offset(x1 * scale, y1 * scale), Offset(x2 * scale, y2 * scale),
                    strokeWidth = 1.8f * scale, cap = StrokeCap.Round)
            if (remove) {
                line(3, 6, 21, 6); line(9, 3, 15, 3)
                line(5, 6, 6, 21); line(6, 21, 18, 21); line(18, 21, 19, 6)
                line(10, 10, 10, 17); line(14, 10, 14, 17)
            } else {
                line(4, 15, 16, 3); line(16, 3, 21, 8); line(21, 8, 9, 20)
                line(9, 20, 3, 21); line(3, 21, 4, 15); line(13, 6, 18, 11)
            }
        }
        Label(text, color = tint, size = 17, strong = true)
    }
}
