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
import androidx.compose.ui.window.Dialog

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

@OptIn(ExperimentalFoundationApi::class)
internal fun Modifier.bookTarget(onOpen: () -> Unit, onManage: () -> Unit) =
    combinedClickable(role = Role.Button, onClick = onOpen, onLongClick = onManage, onLongClickLabel = "管理书籍")

@Composable
internal fun BookDialog(onDismiss: () -> Unit, content: @Composable () -> Unit) {
    Dialog(onDismissRequest = onDismiss, content = content)
}

@Composable
internal fun NameInput(
    value: TextFieldValue, onValueChange: (TextFieldValue) -> Unit, submit: () -> Unit, hint: String = "输入书名", secret: Boolean = false
) {
    val colors = LocalPalette.current
    OutlinedTextField(
        value = value, onValueChange = onValueChange,
        modifier = Modifier.fillMaxWidth(), singleLine = true,
        placeholder = { Text(hint, color = colors.secondary) },
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            imeAction = ImeAction.Done
        ),
        keyboardActions = KeyboardActions(onDone = { submit() }),
        shape = RoundedCornerShape(12.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = colors.ink, unfocusedTextColor = colors.ink,
            cursorColor = colors.accent, focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.secondary
        )
    )
}
