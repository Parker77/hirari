package org.hirari.browser.core

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.hirari_uniffi.HirariEngine
import java.io.File

data class RubySegment(val text: String, val ruby: String?)

data class DictEntry(
    val id: Long,
    val source: String,
    val lang: String,
    val expression: String,
    val reading: String,
    val altReadings: List<String>,
    val glosses: List<String>,
)

data class KanjiInfo(
    val literal: String,
    val onyomi: List<String>,
    val kunyomi: List<String>,
    val meaningsEn: List<String>,
    val strokeCount: Int?,
)

data class ExampleSentence(
    val ja: String,
    val en: String,
    val rubySegments: List<RubySegment>,
)

data class LookupResult(
    val matchedSurface: String,
    val matchCharStart: Int,
    val matchCharEnd: Int,
    val inContextReading: String,
    val rubySegments: List<RubySegment>,
    val alternativeReadings: List<String>,
    val inflectionChain: List<String>,
    val entries: List<DictEntry>,
    val kanjiBreakdown: List<KanjiInfo>,
    val examples: List<ExampleSentence>,
)

/**
 * Thread-safe Kotlin bridge wrapping the UniFFI-generated `HirariEngine` (Rust core).
 */
class HirariCoreBridge(context: Context) {
    val dataDir: File = File(context.filesDir, "data").apply { mkdirs() }
    @Volatile
    private var engine: HirariEngine = HirariEngine(dataDir.absolutePath)

    fun reloadEngine() {
        engine = HirariEngine(dataDir.absolutePath)
    }

    suspend fun importDataFiles(context: Context, uris: List<Uri>): List<String> =
        withContext(Dispatchers.IO) {
            val imported = mutableListOf<String>()
            val cr = context.contentResolver
            for (uri in uris) {
                var displayName: String? = null
                cr.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                    if (c.moveToFirst()) displayName = c.getString(0)
                }
                val name = displayName?.substringAfterLast('/') ?: continue
                val targetName = when {
                    name.endsWith(".dic.zst", ignoreCase = true) -> "unidic.dic.zst"
                    name.endsWith(".db", ignoreCase = true) -> "hirari_dict.db"
                    name.endsWith(".dat", ignoreCase = true) -> "hirari_filters.dat"
                    else -> continue
                }
                val dst = File(dataDir, targetName)
                val tmp = File(dataDir, "$targetName.tmp")
                cr.openInputStream(uri)?.use { input ->
                    tmp.outputStream().use { output -> input.copyTo(output) }
                } ?: continue
                if (dst.exists()) dst.delete()
                tmp.renameTo(dst)
                imported.add(targetName)
            }
            if (imported.isNotEmpty()) {
                reloadEngine()
            }
            imported
        }

    fun isTokenizerReady(): Boolean = engine.isTokenizerReady()
    fun hasDictionary(): Boolean = engine.hasDictionary()
    fun hasAdblock(): Boolean = engine.hasAdblock()

    fun shouldBlockRequest(url: String, sourceUrl: String, resourceType: String): Boolean =
        engine.shouldBlockRequest(url, sourceUrl, resourceType)

    suspend fun lookupInContext(sentence: String, charOffset: Int): LookupResult? =
        withContext(Dispatchers.IO) {
            val raw = engine.lookupInContextJson(sentence, charOffset.toUInt(), 3u, true)
                ?: return@withContext null
            parseLookupResult(raw)
        }

    suspend fun searchDict(query: String, limit: Int = 50): List<DictEntry> =
        withContext(Dispatchers.IO) {
            val raw = engine.searchDictJson(query, limit.toUInt())
            parseEntries(JSONArray(raw))
        }

    suspend fun renderReaderHtml(
        rawHtml: String,
        sourceUrl: String,
        vertical: Boolean,
        darkTheme: Boolean,
        fontSizePx: Int,
    ): String? = withContext(Dispatchers.IO) {
        engine.renderReaderHtml(rawHtml, sourceUrl, vertical, darkTheme, fontSizePx.toUShort())
    }

    private fun jsonStringList(arr: JSONArray?): List<String> {
        if (arr == null) return emptyList()
        return List(arr.length()) { arr.optString(it) }.filter { it.isNotEmpty() }
    }

    private fun parseRuby(arr: JSONArray?): List<RubySegment> {
        if (arr == null) return emptyList()
        return List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            RubySegment(
                text = o.optString("text"),
                ruby = if (o.isNull("ruby")) null else o.optString("ruby"),
            )
        }
    }

    private fun parseEntries(arr: JSONArray?): List<DictEntry> {
        if (arr == null) return emptyList()
        return List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            DictEntry(
                id = o.optLong("id"),
                source = o.optString("source"),
                lang = o.optString("lang"),
                expression = o.optString("expression"),
                reading = o.optString("reading"),
                altReadings = jsonStringList(o.optJSONArray("alt_readings")),
                glosses = jsonStringList(o.optJSONArray("glosses")),
            )
        }
    }

    private fun parseLookupResult(raw: String): LookupResult {
        val o = JSONObject(raw)
        val kanjiArr = o.optJSONArray("kanji_breakdown")
        val kanji = if (kanjiArr == null) emptyList() else List(kanjiArr.length()) { i ->
            val k = kanjiArr.getJSONObject(i)
            KanjiInfo(
                literal = k.optString("literal"),
                onyomi = jsonStringList(k.optJSONArray("onyomi")),
                kunyomi = jsonStringList(k.optJSONArray("kunyomi")),
                meaningsEn = jsonStringList(k.optJSONArray("meanings_en")),
                strokeCount = if (k.isNull("stroke_count")) null else k.optInt("stroke_count"),
            )
        }
        val exArr = o.optJSONArray("examples")
        val examples = if (exArr == null) emptyList() else List(exArr.length()) { i ->
            val e = exArr.getJSONObject(i)
            ExampleSentence(
                ja = e.optString("ja"),
                en = e.optString("en"),
                rubySegments = parseRuby(e.optJSONArray("ruby_segments")),
            )
        }
        return LookupResult(
            matchedSurface = o.optString("matched_surface"),
            matchCharStart = o.optInt("match_char_start"),
            matchCharEnd = o.optInt("match_char_end"),
            inContextReading = o.optString("in_context_reading"),
            rubySegments = parseRuby(o.optJSONArray("ruby_segments")),
            alternativeReadings = jsonStringList(o.optJSONArray("alternative_readings")),
            inflectionChain = jsonStringList(o.optJSONArray("inflection_chain")),
            entries = parseEntries(o.optJSONArray("entries")),
            kanjiBreakdown = kanji,
            examples = examples,
        )
    }
}
