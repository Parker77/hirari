package org.hirari.browser.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Showa Editorial Palette tuned to WCAG AAA (>= 7:1 normal text contrast)
private val KinariLightScheme = lightColorScheme(
    primary = Color(0xFF8B2013),          // 朱色 Shu-iro (7.3:1 on Kinari)
    onPrimary = Color(0xFFFBF9F4),
    primaryContainer = Color(0xFFEDE1D7),
    onPrimaryContainer = Color(0xFF1A1714),
    background = Color(0xFFF4EFE6),       // 生成り Kinari paper
    onBackground = Color(0xFF1A1714),     // 15.2:1
    surface = Color(0xFFEAE3D5),
    onSurface = Color(0xFF1A1714),
    surfaceVariant = Color(0xFFFBF9F4),
    onSurfaceVariant = Color(0xFF453F38), // 8.9:1
    outline = Color(0xFF6B655D),
)

private val YodokuDarkScheme = darkColorScheme(
    primary = Color(0xFFF5A482),          // 柿色 Kaki-iro (8.7:1 on Yodoku)
    onPrimary = Color(0xFF16181C),
    primaryContainer = Color(0xFF2D2523),
    onPrimaryContainer = Color(0xFFEFECE6),
    background = Color(0xFF16181C),       // 夜読 Yodoku sumi
    onBackground = Color(0xFFEFECE6),     // 15.0:1
    surface = Color(0xFF1E2127),
    onSurface = Color(0xFFEFECE6),
    surfaceVariant = Color(0xFF252931),
    onSurfaceVariant = Color(0xFFB8B2A6), // 8.4:1
    outline = Color(0xFF8C867B),
)

@Composable
fun HirariTheme(
    darkTheme: Boolean,
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = if (darkTheme) YodokuDarkScheme else KinariLightScheme,
        content = content,
    )
}
