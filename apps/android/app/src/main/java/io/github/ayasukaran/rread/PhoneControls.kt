package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
internal fun NativeText(text: String, modifier: Modifier, style: TextStyle, lines: Int) {
    Text(text, modifier = modifier, style = style, maxLines = lines, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun Command(label: String, selected: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = LocalPalette.current
    TextButton(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(12.dp),
        colors = ButtonDefaults.textButtonColors(
            containerColor = if (selected) colors.selection else Color.Transparent,
            contentColor = if (selected) colors.accent else colors.ink,
            disabledContentColor = colors.secondary.copy(alpha = .45f)
        ),
        modifier = Modifier.defaultMinSize(minWidth = 44.dp),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
    ) { Text(label, fontSize = 15.sp, maxLines = 1) }
}

internal fun Modifier.readableTarget(onClick: () -> Unit) = clickable(role = Role.Button, onClick = onClick)
