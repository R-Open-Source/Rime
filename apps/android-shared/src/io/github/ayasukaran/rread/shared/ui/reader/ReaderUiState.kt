package io.github.ayasukaran.rread.shared.ui.reader

import android.net.Uri
import io.github.ayasukaran.rread.shared.domain.model.*

enum class Filter(val label: String) {
    All("全部"), Novels("小说"), Comics("漫画"), Marked("书签"), Trash("最近删除");
    fun includes(book: Book) = if (book.trashed) this == Trash else when (this) {
        Trash -> false
        All -> true
        Novels -> !book.comic
        Comics -> book.comic
        Marked -> book.marks > 0
    }
}

data class ReaderUiState(
    val books: List<Book> = emptyList(), val reading: Reading? = null,
    val filter: Filter = Filter.All, val panel: Boolean = false,
    val dark: Boolean = false, val font: Int = 20, val fitWidth: Boolean = false,
    val busy: Boolean = false, val syncing: Boolean = false, val connected: Boolean = false,
    val pendingServer: String? = null, val message: String = "",
    val recentlyRemoved: Book? = null
) {
    val shelf get() = books.filter(filter::includes)
}

sealed interface Event {
    data class Selected(val uri: Uri, val config: Boolean) : Event
    data class Open(val book: Book) : Event
    data class Rename(val book: Book, val title: String) : Event
    data class SetTrashed(val book: Book, val trash: Boolean) : Event
    data class Jump(val at: Anchor) : Event
    data class Resize(val layout: Layout) : Event
    data class ChangeFilter(val value: Filter) : Event
    data class Font(val delta: Int) : Event
    data class Notice(val message: String) : Event
    data class Resolve(val local: Boolean) : Event
    data class Confirm(val send: Boolean) : Event
    data object Back : Event
    data object Theme : Event
    data object Fit : Event
    data object Panel : Event
    data object Mark : Event
    data object Sync : Event
    data object Disconnect : Event
}
