package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.runtime.Composable

// The headset uses its system clipboard. It does not request camera access.
@Composable
internal fun ReignLinkActions(inspect: (String) -> Unit, report: (String) -> Unit) {
    PasteReignLink(inspect, report)
}
