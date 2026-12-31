package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import com.pico.spatial.ui.design.TextField
import com.pico.spatial.ui.design.TextFieldDefaults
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

@OptIn(ExperimentalFoundationApi::class)
internal fun Modifier.bookTarget(onOpen: () -> Unit, onManage: () -> Unit) =
    spatialHoverEffect().combinedClickable(role = Role.Button, onClick = onOpen, onLongClick = onManage, onLongClickLabel = "管理书籍")

@Composable
internal fun BookDialog(onDismiss: () -> Unit, content: @Composable () -> Unit) {
    // Keep the dialog inside the same planar surface in both window and stage modes.
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Box(Modifier.matchParentSize().background(Color.Black.copy(alpha = .42f)).clickable(onClick = onDismiss))
        content()
    }
}

@Composable
internal fun NameInput(
    value: TextFieldValue, onValueChange: (TextFieldValue) -> Unit, submit: () -> Unit, hint: String = "输入书名", secret: Boolean = false
) {
    val colors = LocalPalette.current
    TextField(
        value = value, onValueChange = onValueChange,
        modifier = Modifier.fillMaxWidth(), singleLine = true,
        placeholder = { Text(hint, color = colors.secondary) },
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            imeAction = ImeAction.Done
        ),
        keyboardActions = KeyboardActions(onDone = { submit() }),
        colors = TextFieldDefaults.textFieldColors(
            backgroundColor = colors.ink.copy(alpha = .06f), focusedColor = colors.selection,
            textColor = colors.ink, placeholderColor = colors.secondary
        )
    )
}
