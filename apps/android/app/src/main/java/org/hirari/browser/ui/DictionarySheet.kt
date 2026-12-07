package org.hirari.browser.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.hirari.browser.core.DictEntry
import org.hirari.browser.core.LookupResult

enum class DictMode(val label: String) {
    EN("EN (JMdict)"),
    JA("日本語 (J-J)"),
    BOTH("両方"),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DictionarySheet(
    lookup: LookupResult?,
    searchQuery: String?,
    searchEntries: List<DictEntry>,
    hasDataPack: Boolean,
    onImportDataPack: () -> Unit,
    onDismiss: () -> Unit,
) {
    var mode by remember { mutableStateOf(DictMode.EN) }
    val listState = rememberLazyListState()

    // Scroll back to top whenever a new word or search arrives
    LaunchedEffect(lookup, searchQuery) {
        listState.scrollToItem(0)
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = MaterialTheme.colorScheme.background,
        contentColor = MaterialTheme.colorScheme.onBackground,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = 24.dp)
        ) {
            // 0ms mode switcher (filters already-fetched Both-mode result in memory!)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                DictMode.entries.forEach { m ->
                    FilterChip(
                        selected = mode == m,
                        onClick = { mode = m },
                        label = { Text(m.label) },
                        modifier = Modifier.weight(1f),
                    )
                }
            }
            Spacer(Modifier.height(10.dp))

            val filterEntries: (List<DictEntry>) -> List<DictEntry> = { list ->
                when (mode) {
                    DictMode.EN -> list.filter { it.lang == "en" }
                    DictMode.JA -> list.filter { it.lang == "ja" }
                    DictMode.BOTH -> list
                }
            }

            LazyColumn(
                state = listState,
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 460.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (lookup != null) {
                    item {
                        Text(
                            text = lookup.matchedSurface,
                            fontSize = 26.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            text = "文脈の読み: ${lookup.inContextReading}",
                            color = MaterialTheme.colorScheme.primary,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 14.sp,
                        )
                        if (lookup.inflectionChain.isNotEmpty()) {
                            Text(
                                text = "活用: ${lookup.inflectionChain.joinToString(" → ")}",
                                color = MaterialTheme.colorScheme.primary,
                                fontSize = 12.sp,
                            )
                        }
                        if (lookup.alternativeReadings.isNotEmpty()) {
                            Text(
                                text = "他の読み: ${lookup.alternativeReadings.joinToString("・")}",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 12.sp,
                            )
                        }
                        HorizontalDivider(Modifier.padding(vertical = 8.dp))
                    }

                    val visible = filterEntries(lookup.entries)
                    if (visible.isEmpty()) {
                        item {
                            Text(
                                "この辞書モードでは項目が見つかりませんでした。",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    } else {
                        items(visible, key = { it.id }) { entry ->
                            EntryCard(entry)
                        }
                    }

                    if (lookup.kanjiBreakdown.isNotEmpty()) {
                        item {
                            Text(
                                "漢字 / Kanji",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(top = 8.dp),
                            )
                        }
                        items(lookup.kanjiBreakdown, key = { it.literal }) { k ->
                            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                                Row(
                                    modifier = Modifier.padding(10.dp),
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    Text(
                                        k.literal,
                                        fontSize = 28.sp,
                                        fontWeight = FontWeight.Bold,
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                    Column {
                                        Text(
                                            "音: ${k.onyomi.joinToString("・")} / 訓: ${k.kunyomi.joinToString("・")}",
                                            fontSize = 13.sp,
                                        )
                                        Text(
                                            k.meaningsEn.take(5).joinToString(", "),
                                            fontSize = 12.sp,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    if (lookup.examples.isNotEmpty()) {
                        item {
                            Text(
                                "例文 / Examples (Tatoeba)",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(top = 8.dp),
                            )
                        }
                        items(lookup.examples) { ex ->
                            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.padding(10.dp)) {
                                    Text(ex.ja, fontSize = 15.sp)
                                    Spacer(Modifier.height(3.dp))
                                    Text(
                                        ex.en,
                                        fontSize = 12.sp,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                    }
                } else if (searchQuery != null) {
                    val visible = filterEntries(searchEntries)
                    item {
                        Text(
                            "検索結果: $searchQuery (${visible.size})",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    items(visible, key = { it.id }) { entry ->
                        EntryCard(entry)
                    }
                } else if (!hasDataPack) {
                    item {
                        ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                            Column(
                                modifier = Modifier.padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Text(
                                    "オフライン辞書・形態素解析データが未導入です",
                                    fontWeight = FontWeight.Bold,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                                Text(
                                    "漢字の読み・辞書表示を使うには、PCで生成した unidic.dic.zst と hirari_dict.db（任意で hirari_filters.dat）を端末にコピーし、下のボタンから読み込んでください。",
                                    fontSize = 13.sp,
                                )
                                Button(onClick = onImportDataPack) {
                                    Text("データファイルを選択 / Import Data Pack")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun EntryCard(entry: DictEntry) {
    ElevatedCard(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(10.dp)) {
            Text(
                text = "${entry.expression} 【${entry.reading}】 · ${entry.source}",
                fontSize = 12.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(4.dp))
            entry.glosses.take(6).forEachIndexed { idx, g ->
                Text("${idx + 1}. $g", fontSize = 14.sp)
            }
        }
    }
}
