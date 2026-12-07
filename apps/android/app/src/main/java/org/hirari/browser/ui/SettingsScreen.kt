package org.hirari.browser.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    darkTheme: Boolean,
    defaultJsEnabled: Boolean,
    hoverHighlight: Boolean,
    hasDictionary: Boolean,
    hasAdblock: Boolean,
    tokenizerReady: Boolean,
    dataDirPath: String,
    importingData: Boolean,
    onImportDataPack: () -> Unit,
    onDarkThemeChange: (Boolean) -> Unit,
    onDefaultJsChange: (Boolean) -> Unit,
    onHighlightChange: (Boolean) -> Unit,
    onBack: () -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("設定・情報—Hirari (ひらり)") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                    }
                },
            )
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("外観と動作 / Appearance & Behavior", fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    SettingSwitchRow("夜読ダークテーマ / Yodoku Dark Theme", darkTheme, onDarkThemeChange)
                    HorizontalDivider()
                    SettingSwitchRow("デフォルトでJavaScriptを有効 / Default JS ON", defaultJsEnabled, onDefaultJsChange)
                    HorizontalDivider()
                    SettingSwitchRow("タップ強調表示 / Gentle Word Highlight", hoverHighlight, onHighlightChange)
                }
            }

            Text("オフラインデータ状態 / Offline Data Pack", fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("UniDic Tokenizer: ${if (tokenizerReady) "Ready" else "Not found / Loading"}")
                    Text("SQLite Dictionary: ${if (hasDictionary) "Ready" else "Missing hirari_dict.db"}")
                    Text("Adblock Filters: ${if (hasAdblock) "Ready" else "Missing hirari_filters.dat"}")
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Data directory: $dataDirPath",
                        fontSize = 12.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(6.dp))
                    Button(
                        onClick = onImportDataPack,
                        enabled = !importingData,
                    ) {
                        Text(
                            if (importingData) "読み込み中… / Importing…"
                            else "データファイルを選択 / Import Data Pack"
                        )
                    }
                }
            }

            Text("ライセンス・免責事項 / License & Disclaimer", fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("License: GNU AGPL-3.0-only (Zero telemetry, zero dial-home).", fontSize = 13.sp)
                    Text(
                        "免責事項: Hirari (ひらり) は独立したオープンソースブラウザであり、スタートページに記載された外部サイト（Wikipedia、青空文庫、NHK等）とは一切関係・提携していません。",
                        fontSize = 12.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        "Third-Party Data: UniDic (BSD-3-Clause), JMdict & KANJIDIC2 (CC BY-SA 4.0), Japanese Wiktionary (CC BY-SA 4.0), Tatoeba (CC BY 2.0 FR), EasyList/EasyPrivacy/AdGuard JP (GPLv3).",
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun SettingSwitchRow(label: String, checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, modifier = Modifier.weight(1f), fontSize = 14.sp)
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
