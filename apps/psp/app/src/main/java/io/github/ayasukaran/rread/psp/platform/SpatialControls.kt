package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import com.pico.spatial.ui.design.Button
import com.pico.spatial.ui.design.ButtonDefaults
import com.pico.spatial.ui.design.PicoTheme
import com.pico.spatial.ui.design.Text
import com.pico.spatial.ui.foundation.hover.spatialHoverEffect

@Composable
internal fun NativeText(text: String, modifier: Modifier, style: TextStyle, lines: Int) {
    Text(
        text, modifier = modifier, style = PicoTheme.typography.bodyMedium.merge(style),
        color = style.color, maxLines = lines, overflow = TextOverflow.Ellipsis
    )
}

@Composable
internal fun Command(label: String, selected: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = LocalPalette.current
    Button(
        onClick = onClick, enabled = enabled, size = ButtonDefaults.Regular,
        colors = ButtonDefaults.buttonColors(
            containerColor = if (selected) colors.selection else colors.ink.copy(alpha = .06f),
            contentColor = if (selected) colors.accent else colors.ink
        )
    ) { Text(label) }
}

internal fun Modifier.readableTarget(onClick: () -> Unit) =
    spatialHoverEffect().clickable(role = Role.Button, onClick = onClick)
