package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

// The shelf and reading surface use the same colors as the GPUI client.
internal data class Palette(
    val background: Color, val paper: Color, val ink: Color, val secondary: Color,
    val accent: Color, val selection: Color, val haze: Color, val dusk: Color
)

internal val day = Palette(
    Color(0xFFFCFDFF), Color(0xFFFBFAF7), Color(0xFF202433), Color(0xFF636D80), // design-style: fixed-figma-color desktop/src/ui.rs DAY
    Color(0xFF3859BD), Color(0xFFCDDCF9), Color(0xFFDCEAFB), Color(0xFFEBE5F9) // design-style: fixed-figma-color desktop DAY sidebar gradient
)
internal val night = Palette(
    Color(0xFF1C1E25), Color(0xFF1D2025), Color(0xFFF1F2FA), Color(0xFFA5ADC0), // design-style: fixed-figma-color desktop/src/ui.rs NIGHT
    Color(0xFFA5BAFF), Color(0xFF2E3A57), Color(0xFF1B2A42), Color(0xFF292137) // design-style: fixed-figma-color desktop NIGHT sidebar gradient
)
internal val LocalPalette = staticCompositionLocalOf { day }
internal val SpatialWindow = staticCompositionLocalOf { false }

@Composable
internal fun Label(
    text: String, modifier: Modifier = Modifier, size: Int = 16,
    color: Color = LocalPalette.current.ink, strong: Boolean = false,
    lines: Int = 1, prose: Boolean = false
) {
    val scale = if (SpatialWindow.current && !prose) 1.23f else 1f
    NativeText(text, modifier, TextStyle(
        color = color, fontSize = (size * scale).sp,
        lineHeight = (size * scale * if (prose) 1.75f else 1.4f).sp,
        fontWeight = if (strong) FontWeight.SemiBold else FontWeight.Normal,
        fontFamily = if (prose) FontFamily.Serif else FontFamily.SansSerif
    ), lines)
}
