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
import io.github.ayasukaran.rread.shared.data.repository.samples
import io.github.ayasukaran.rread.shared.domain.model.Book
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

private val covers = listOf(Color(0xFF0C2B45), Color(0xFF752819), Color(0xFF123B37)) // design-style: fixed-figma-color desktop/src/ui/shelf.rs feature

@Composable
internal fun Shelf(state: ReaderUiState, dispatch: (Event) -> Unit, artwork: suspend (Book) -> Bitmap?) {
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
    val recent = books.firstOrNull { it.started } ?: books.firstOrNull()
    if (spatial && state.books.isEmpty() && !state.busy) {
        WideIntro(pictures, dispatch)
        return
    }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(if (spatial) 158.dp else 105.dp),
        contentPadding = PaddingValues(top = 6.dp, bottom = 32.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
        horizontalArrangement = Arrangement.spacedBy(if (spatial) 22.dp else 14.dp)
    ) {
        if (state.books.isEmpty() && !state.busy) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(top = 24.dp, bottom = 12.dp)) {
                    Label("从一篇短篇开始", size = 20, strong = true)
                    Label("点封面试读，或导入自己的 TXT、EPUB、CBZ 和图片 ZIP。",
                        Modifier.padding(top = 8.dp), 15, colors.secondary, lines = 3)
                }
            }
            items(samples.size) { index ->
                Jacket(samples[index].first, pictures.getOrNull(index), null, index, "试读") {
                    dispatch(Event.Sample(index))
                }
            }
        } else if (state.books.isNotEmpty()) {
            if (recent != null) item(span = { GridItemSpan(maxLineSpan) }) {
                val design = design(recent.title)
                val base = covers[design]
                Box(
                    Modifier.fillMaxWidth().height(if (spatial) 192.dp else 166.dp)
                        .clip(RoundedCornerShape(18.dp)).background(base)
                        .readableTarget { dispatch(Event.Open(recent)) }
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
            if (books.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) {
                Label("这个分类里还没有书", color = colors.secondary)
            }
            items(books, key = { it.id }) { book ->
                val image by produceState<Bitmap?>(null, book.id) { value = artwork(book) }
                val index = design(book.title)
                val info = when {
                    book.conflict != null -> "选择进度"
                    book.started -> "${book.format.uppercase()} · ${(book.fraction * 100).roundToInt()}%"
                    else -> "${book.format.uppercase()} · 未读"
                }
                Jacket(book.title, pictures.getOrNull(index), image, index, info) { dispatch(Event.Open(book)) }
            }
        }
    }
}

@Composable
private fun WideIntro(pictures: List<Bitmap>, dispatch: (Event) -> Unit) {
    val colors = LocalPalette.current
    BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val cover = (maxHeight * .32f).coerceIn(106.dp, 194.dp)
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(26.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                for (index in listOf(1, 0, 2)) {
                    val width = if (index == 0) cover else cover * .84f
                    val title = samples[index].first
                    val shape = RoundedCornerShape(4.dp, 10.dp, 10.dp, 4.dp)
                    Box(Modifier.width(width).aspectRatio(.69f)
                        .shadow(10.dp, shape).clip(shape).background(covers[index])
                        .readableTarget { dispatch(Event.Sample(index)) }) {
                        pictures.getOrNull(index)?.let {
                            Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
                        }
                        Label(title, Modifier.padding(horizontal = 12.dp, vertical = 21.dp),
                            size = (width.value * .14f).toInt(), color = Color.White, strong = true, prose = true)
                    }
                }
            }
            Label("把想读的书带进来", Modifier.padding(top = 28.dp), 24, strong = true)
            Label("点封面试读，也可以导入 TXT、EPUB、CBZ 或图片 ZIP。",
                Modifier.padding(top = 8.dp), 16, colors.secondary)
        }
    }
}

private fun design(title: String): Int = samples.indexOfFirst { it.first == title }.takeIf { it >= 0 }
    ?: (title.toByteArray().fold(7uL) { acc, byte -> acc * 31uL + byte.toUByte().toULong() } % 3uL).toInt()

@Composable
private fun Jacket(
    title: String, stock: Bitmap?, artwork: Bitmap?, index: Int, info: String, onClick: () -> Unit
) {
    val shape = RoundedCornerShape(3.dp, 9.dp, 9.dp, 3.dp)
    Column(Modifier.readableTarget(onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(.69f).shadow(5.dp, shape).clip(shape).background(covers[index])) {
            (artwork ?: stock)?.let {
                Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
            }
            if (artwork == null) Label(title, Modifier.padding(12.dp, 16.dp), 17, Color.White, true, 3, true)
            Box(Modifier.width(5.dp).fillMaxHeight().background(Color.Black.copy(alpha = .14f)))
        }
        Label(title, Modifier.padding(top = 10.dp), size = 15, strong = true)
        Label(info, size = 13, color = LocalPalette.current.secondary)
    }
}
