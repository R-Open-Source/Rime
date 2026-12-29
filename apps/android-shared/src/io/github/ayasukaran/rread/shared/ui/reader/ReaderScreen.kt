package io.github.ayasukaran.rread.shared.ui.reader

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.ayasukaran.rread.shared.DocumentPicker

@Composable
fun ReaderScreen(
    spatial: Boolean = false,
    onTheme: (Boolean) -> Unit = {},
    stage: (@Composable () -> Unit)? = null
) {
    val context = LocalContext.current
    val factory = remember(context) { ReaderViewModel.Factory(context) }
    val model: ReaderViewModel = viewModel(factory = factory)
    val state by model.state.collectAsStateWithLifecycle()
    val colors = if (state.dark) night else day
    val dispatch = model::dispatch
    val updates = model.updates
    var showUpdates by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(state.dark) { onTheme(state.dark) }
    if (!spatial) BackHandler(state.reading != null || state.accountOpen) { dispatch(Event.Back) }
    CompositionLocalProvider(LocalPalette provides colors, SpatialWindow provides spatial) {
        val reading = state.reading
        var managedId by rememberSaveable { mutableStateOf<String?>(null) }
        LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
            updates.resumed()
            if (!showUpdates && reading == null && managedId == null && state.connected && !state.accountOpen &&
                !state.busy && !state.syncing) dispatch(Event.Sync)
        }
        val surface = if (reading == null) colors.background else colors.paper
        Box(Modifier.fillMaxSize().background(surface)) {
            Box(
                Modifier.fillMaxWidth().fillMaxHeight(.38f)
                    .background(Brush.horizontalGradient(listOf(colors.haze, colors.dusk, surface)))
                    .background(Brush.verticalGradient(listOf(surface.copy(alpha = 0f), surface)))
            )
            val shell = if (spatial) Modifier else Modifier.windowInsetsPadding(WindowInsets.safeDrawing)
            Column(shell.fillMaxSize().padding(horizontal = if (spatial) 32.dp else 16.dp)) {
                Row(
                    Modifier.fillMaxWidth().height(if (spatial) 86.dp else 68.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (spatial) 12.dp else 0.dp)
                ) {
                    if (reading != null) {
                        Command(if (state.panel) "收起" else "书架") { dispatch(Event.Back) }
                    }
                    BoxWithConstraints(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                        val compact = !spatial && maxWidth < 96.dp
                        Label(reading?.book?.title ?: if (compact) "书架" else "我的书架",
                            size = if (reading == null && !compact) 24 else 18, strong = true)
                    }
                    if (reading == null) {
                        Command("更新", updates.candidate != null, !state.accountOpen) {
                            showUpdates = true
                            updates.open()
                        }
                        model.account.Button()
                    } else {
                        Command("目录", state.panel) { dispatch(Event.Panel) }
                    }
                    Command(if (state.dark) "日间" else "夜间") { dispatch(Event.Theme) }
                    if (reading == null) {
                        Command("导入", true, !state.busy && !state.accountOpen) { DocumentPicker.start(context) }
                    } else {
                        Command(if (reading.marked) "已标" else "书签", reading.marked, !state.busy) {
                            dispatch(Event.Mark)
                        }
                    }
                    stage?.invoke()
                }
                when {
                    state.accountOpen -> model.account.Panel()
                    else -> {
                        if (state.message.isNotEmpty() || (reading == null && state.connected)) {
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Label(state.message.ifBlank { "书库同步已开启" },
                                    Modifier.weight(1f), 14, colors.secondary, lines = 3)
                                state.recentlyRemoved?.let { book ->
                                    Command("撤销", true, !state.busy) { dispatch(Event.SetTrashed(book, false)) }
                                }
                                if (state.message.isNotEmpty()) {
                                    Command("关闭") { dispatch(Event.Notice("")) }
                                }
                            }
                        }
                        if (reading == null) {
                            Shelf(state, dispatch, model::artwork) { if (!state.busy) managedId = it.id }
                        } else {
                            ReadingPane(state, reading, dispatch)
                        }
                    }
                }
            }
            if (showUpdates && reading == null && !state.accountOpen) {
                UpdateDialog(updates, !state.busy && !state.syncing) { showUpdates = false }
            }
            managedId?.let { id ->
                val book = state.books.firstOrNull { it.id == id && !it.trashed }
                if (book == null || reading != null || state.accountOpen) {
                    LaunchedEffect(id) { managedId = null }
                } else {
                    BookActions(book, { managedId = null }, dispatch)
                }
            }
        }
    }
}
