package io.github.ayasukaran.rread.shared.ui.reader

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.ayasukaran.rread.shared.DocumentPicker
import io.github.ayasukaran.rread.shared.domain.model.Book
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

private val covers = listOf(Color(0xFF0C2B45), Color(0xFF752819), Color(0xFF123B37)) // design-style: fixed-figma-color desktop/src/ui/shelf.rs feature

@Composable
internal fun Shelf(
    state: ReaderUiState, dispatch: (Event) -> Unit, artwork: suspend (Book) -> Bitmap?, manage: (Book) -> Unit
) {
    val colors = LocalPalette.current
    val spatial = SpatialWindow.current
    val context = LocalContext.current
    val pictures by produceState<List<Bitmap>>(emptyList(), context) {
        value = withContext(Dispatchers.IO) {
            val sheet = context.assets.open("landscapes.png").use { BitmapFactory.decodeStream(it) }
            val width = sheet.width / 3
            List(3) { Bitmap.createBitmap(sheet, it * width + 3, 0, width - 6, sheet.height) }
                .also { sheet.recycle() }
        }
    }
    val books = state.shelf
    val trash = state.filter == Filter.Trash
    val recent = if (trash) null else books.firstOrNull { it.started } ?: books.firstOrNull()
    if (state.books.isEmpty() && !state.busy) {
        EmptyShelf(pictures) { DocumentPicker.start(context) }
        return
    }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(if (spatial) 158.dp else 105.dp),
        contentPadding = PaddingValues(top = 6.dp, bottom = 32.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
        horizontalArrangement = Arrangement.spacedBy(if (spatial) 22.dp else 14.dp)
    ) {
        if (state.books.isNotEmpty()) {
            if (recent != null) item(span = { GridItemSpan(maxLineSpan) }) {
                val design = design(recent.title)
                val base = covers[design]
                Box(
                    Modifier.fillMaxWidth().height(if (spatial) 192.dp else 166.dp)
                        .clip(RoundedCornerShape(18.dp)).background(base)
                        .bookTarget({ dispatch(Event.Open(recent)) }, { manage(recent) })
                ) {
                    pictures.getOrNull(design)?.let {
                        Image(it.asImageBitmap(), contentDescription = null,
                            modifier = Modifier.fillMaxHeight().fillMaxWidth(.64f).align(Alignment.CenterEnd),
                            contentScale = ContentScale.Crop, alignment = androidx.compose.ui.BiasAlignment(0f, .24f))
                    }
                    Box(Modifier.matchParentSize().background(Brush.horizontalGradient(
                        .38f to base, .9f to base.copy(alpha = 0f)
                    )))
                    Column(Modifier.align(Alignment.CenterStart).fillMaxWidth(.77f).padding(start = 22.dp)) {
                        Label(if (recent.started) "上次阅读" else "最近添加", size = 13, color = Color.White)
                        Label(recent.title, Modifier.padding(top = 6.dp), 25, Color.White, strong = true)
                        Label(recent.status, size = 14, color = Color.White)
                        Label(if (recent.started) "继续阅读  →" else "开始阅读  →",
                            Modifier.padding(top = 14.dp), 15, Color.White, strong = true)
                    }
                    More(recent, true, Modifier.align(Alignment.TopEnd).padding(6.dp), manage)
                }
            }
            item(span = { GridItemSpan(maxLineSpan) }) {
                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(if (spatial) 10.dp else 2.dp)
                ) {
                    Filter.entries.forEach { filter ->
                        Command(filter.label, filter == state.filter) { dispatch(Event.ChangeFilter(filter)) }
                    }
                }
            }
            if (trash) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Label(when {
                        books.isEmpty() -> "最近删除为空"
                        state.connected -> "恢复后，其他设备会在下次同步时重新显示这本书。"
                        else -> "恢复后可继续阅读，书签和进度都会保留。"
                    },
                        size = 14, color = colors.secondary, lines = 3)
                }
                items(books, key = { it.id }, span = { GridItemSpan(maxLineSpan) }) { book ->
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        val index = design(book.title)
                        Box(Modifier.width(if (spatial) 58.dp else 42.dp).aspectRatio(.69f)
                            .clip(RoundedCornerShape(5.dp)).background(covers[index])) {
                            pictures.getOrNull(index)?.let {
                                Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
                            }
                        }
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                            Label(book.title, strong = true, lines = 2)
                            Label(if (book.cloudOnly) "恢复时下载原件" else "${book.format.uppercase()}  ·  ${book.marks} 个书签",
                                size = 14, color = colors.secondary)
                        }
                        Command("恢复", selected = true, enabled = !state.busy) {
                            dispatch(Event.SetTrashed(book, false))
                        }
                    }
                }
                return@LazyVerticalGrid
            }
            if (books.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) {
                val removed = state.books.count { it.trashed }
                Label(if (removed > 0 && state.filter == Filter.All) "书架已空，可在「最近删除」中恢复书籍。"
                    else "这个分类里还没有书", color = colors.secondary, lines = 3)
            }
            items(books, key = { it.id }) { book ->
                val image by produceState<Bitmap?>(null, book.id) { value = artwork(book) }
                val index = design(book.title)
                val info = when {
                    book.conflict != null -> "选择进度"
                    book.started -> "${book.format.uppercase()} · ${(book.fraction * 100).roundToInt()}%"
                    else -> "${book.format.uppercase()} · 未读"
                }
                Jacket(book, pictures.getOrNull(index), image, index, info, manage) { dispatch(Event.Open(book)) }
            }
        }
    }
}

@Composable
private fun EmptyShelf(pictures: List<Bitmap>, onImport: () -> Unit) {
    val colors = LocalPalette.current
    val spatial = SpatialWindow.current
    BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val spacing = if (spatial) 26.dp else 12.dp
        val cover = minOf(maxHeight * .32f, (maxWidth - spacing * 2) / 2.75f, 194.dp)
        Column(
            modifier = Modifier.verticalScroll(rememberScrollState()).padding(vertical = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(spacing),
                verticalAlignment = Alignment.CenterVertically) {
                for (index in listOf(1, 0, 2)) {
                    val width = if (index == 0) cover else cover * .84f
                    val shape = RoundedCornerShape(4.dp, 10.dp, 10.dp, 4.dp)
                    Box(Modifier.width(width).aspectRatio(.69f)
                        .shadow(10.dp, shape).clip(shape).background(covers[index])) {
                        pictures.getOrNull(index)?.let {
                            Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
                        }
                    }
                }
            }
            Label("把想读的书带进来", Modifier.padding(top = 28.dp), if (spatial) 24 else 21, strong = true)
            Label("支持 TXT、EPUB、CBZ 和图片 ZIP", Modifier.padding(top = 8.dp),
                if (spatial) 16 else 14, colors.secondary, lines = 2)
            Spacer(Modifier.height(20.dp))
            Command("选择文件", true, true, onImport)
        }
    }
}

private fun design(title: String): Int =
    (title.toByteArray().fold(7uL) { acc, byte -> acc * 31uL + byte.toUByte().toULong() } % 3uL).toInt()

@Composable
private fun Jacket(
    book: Book, stock: Bitmap?, artwork: Bitmap?, index: Int, info: String,
    manage: (Book) -> Unit, onClick: () -> Unit
) {
    val shape = RoundedCornerShape(3.dp, 9.dp, 9.dp, 3.dp)
    val title = book.title
    Column(Modifier.bookTarget(onClick) { manage(book) }) {
        Box(Modifier.fillMaxWidth().aspectRatio(.69f).shadow(5.dp, shape).clip(shape).background(covers[index])) {
            (artwork ?: stock)?.let {
                Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
            }
            if (artwork == null) Label(title, Modifier.padding(12.dp, 16.dp), 17, Color.White, true, 3, true)
            Box(Modifier.width(5.dp).fillMaxHeight().background(Color.Black.copy(alpha = .14f)))
        }
        Box(Modifier.fillMaxWidth().padding(top = 7.dp)) {
            Column(Modifier.fillMaxWidth().padding(end = if (SpatialWindow.current) 44.dp else 29.dp)) {
                Label(title, size = 15, strong = true)
                Label(info, size = 13, color = LocalPalette.current.secondary)
            }
            More(book, false, Modifier.align(Alignment.CenterEnd).offset(x = 6.dp), manage)
        }
    }
}
