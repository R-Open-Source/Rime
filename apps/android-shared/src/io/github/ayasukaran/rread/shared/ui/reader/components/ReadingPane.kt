package io.github.ayasukaran.rread.shared.ui.reader

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import io.github.ayasukaran.rread.shared.data.repository.sampleBitmap
import io.github.ayasukaran.rread.shared.domain.model.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

@Composable
internal fun ColumnScope.ReadingPane(state: ReaderUiState, reading: Reading, dispatch: (Event) -> Unit) {
    val page = reading.page
    val colors = LocalPalette.current
    val remote = reading.book.conflict
    if (remote != null) {
        Label("两台设备的续读位置不同", strong = true)
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Command("本机 ${page.at.number} · ${page.at.offset}", true) { dispatch(Event.Resolve(true)) }
            Command("云端 ${remote.number} · ${remote.offset}") { dispatch(Event.Resolve(false)) }
        }
    }
    if (state.panel) {
        Contents(reading, dispatch)
        return
    }
    val textSize = if (SpatialWindow.current) state.font + 5 else state.font
    BoxWithConstraints(
        Modifier.weight(1f).widthIn(max = 850.dp).fillMaxWidth().align(Alignment.CenterHorizontally)
            .padding(horizontal = 5.dp),
        contentAlignment = Alignment.TopCenter
    ) {
        val font = textSize * LocalDensity.current.fontScale
        val columns = (maxWidth.value / (font * .56f)).toInt().coerceIn(6, 180)
        val rows = ((maxHeight.value - 82f) / (font * 1.75f)).toInt().coerceIn(1, 100)
        LaunchedEffect(reading.book.id, columns, rows) {
            dispatch(Event.Resize(Layout(columns.toUInt(), rows.toUInt())))
        }
        key(page.at, state.fitWidth) {
            if (page.image == null) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 12.dp)) {
                    val start = page.at.offset == 0u
                    val heading = start && page.body.substringBefore('\n').trim() == page.label
                    val body = if (heading) page.body.substringAfter('\n', "") else page.body
                    if (start) Label(page.label, size = textSize + 3, strong = true, lines = 2, prose = true)
                    else Label(page.label, size = 14, color = colors.secondary)
                    Label(body, Modifier.padding(top = 14.dp), textSize, lines = Int.MAX_VALUE, prose = true)
                }
            } else Comic(page.image, state.fitWidth, page.at)
        }
    }
    Row(
        Modifier.padding(vertical = 6.dp).fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween
    ) {
        Command("上一页", enabled = page.previous != null && !state.busy) {
            page.previous?.let { dispatch(Event.Jump(it)) }
        }
        if (page.image == null) {
            Command("A−", enabled = state.font > 15) { dispatch(Event.Font(-1)) }
            Label("${(page.fraction * 100).roundToInt()}%", size = 14, color = colors.secondary)
            Command("A+", enabled = state.font < 36) { dispatch(Event.Font(1)) }
        } else {
            Label("${page.at.number} / ${reading.book.parts}", size = 14, color = colors.secondary)
            Command(if (state.fitWidth) "整页" else "适宽") { dispatch(Event.Fit) }
        }
        Command("下一页", enabled = page.next != null && !state.busy) {
            page.next?.let { dispatch(Event.Jump(it)) }
        }
    }
}

@Composable
private fun ColumnScope.Contents(reading: Reading, dispatch: (Event) -> Unit) {
    val colors = LocalPalette.current
    val (front, body) = remember(reading.contents) { reading.contents.partition { it.front } }
    val current = reading.contents.lastOrNull { it.at.part <= reading.page.at.part }
    var expanded by remember(reading.book.id) { mutableStateOf(current?.front == true) }
    LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(vertical = 12.dp)) {
        if (reading.marks.isNotEmpty()) {
            item { Label("书签", Modifier.padding(horizontal = 12.dp), 14, colors.secondary) }
            items(reading.marks) { target -> Chapter(target, target.at == reading.pageBookmark?.at, dispatch) }
        }
        item { Label("目录", Modifier.padding(12.dp), 14, colors.secondary) }
        if (front.isNotEmpty()) {
            item { Command(if (expanded) "收起卷首" else "展开卷首", expanded) { expanded = !expanded } }
            if (expanded) items(front) { Chapter(it, it == current, dispatch) }
        }
        items(body) { Chapter(it, it == current, dispatch) }
    }
}

@Composable
private fun Chapter(target: Entry, selected: Boolean, dispatch: (Event) -> Unit) {
    val colors = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp)
            .background(if (selected) colors.selection else Color.Transparent, RoundedCornerShape(12.dp))
            .readableTarget { dispatch(Event.Jump(target.at)) }
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Label(target.name, color = if (selected) colors.accent else colors.ink)
    }
}

@Composable
private fun Comic(path: String, width: Boolean, at: Anchor) {
    var ready by remember(path) { mutableStateOf(false) }
    val image by produceState<Bitmap?>(null, path) {
        value = withContext(Dispatchers.IO) {
            sampleBitmap(2460, 4200) { BitmapFactory.decodeFile(path, it) }
        }
        ready = true
    }
    image?.let {
        val modifier = if (width) Modifier.fillMaxWidth().verticalScroll(rememberScrollState())
            else Modifier.fillMaxSize()
        Image(it.asImageBitmap(), "第 ${at.number} 页", modifier,
            contentScale = if (width) ContentScale.FillWidth else ContentScale.Fit)
    } ?: Label(if (ready) "这页图片无法解码" else "正在载入图片", Modifier.padding(top = 48.dp))
}
