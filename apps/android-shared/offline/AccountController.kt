package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.runtime.Composable
import io.github.ayasukaran.rread.shared.data.repository.ReaderRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow

internal const val EDITION = "Offline"

// No authentication bindings, background jobs, or account controls in this source set.
@Suppress("UNUSED_PARAMETER")
internal class AccountController(
    context: android.content.Context,
    scope: CoroutineScope,
    repo: ReaderRepository,
    state: MutableStateFlow<ReaderUiState>
) : AutoCloseable {
    @Composable fun Button() = Unit
    @Composable fun Panel() = Unit
    fun dismiss() = Unit
    fun schedule() = Unit
    fun synchronize() = Unit
    override fun close() = Unit
}
