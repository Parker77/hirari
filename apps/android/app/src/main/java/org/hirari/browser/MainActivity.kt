package org.hirari.browser

import android.annotation.SuppressLint
import android.content.Context
import android.os.Bundle
import android.webkit.*
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import kotlinx.coroutines.launch
import org.hirari.browser.core.DictEntry
import org.hirari.browser.core.HirariCoreBridge
import org.hirari.browser.core.LookupResult
import org.hirari.browser.theme.HirariTheme
import org.hirari.browser.ui.DictionarySheet
import org.hirari.browser.ui.SettingsScreen
import java.io.ByteArrayInputStream

class MainActivity : ComponentActivity() {
    companion object {
        // Official AndroidX WebViewAssetLoader synthetic origin (never hits DNS/network).
        private const val INTERNAL_HOST = "appassets.androidplatform.net"
        private const val INTERNAL_ORIGIN = "https://$INTERNAL_HOST/"

        private val NON_ASCII_PCT_REGEX = Regex("(?:%[89A-Fa-f][0-9A-Fa-f])+")

        /**
         * Decode percent-encoded non-ASCII UTF-8 sequences (e.g., Japanese paths/queries)
         * for readable omnibox display while preserving ASCII reserved/control escapes.
         */
        fun formatDisplayUrl(raw: String): String {
            if (raw.isEmpty() || raw == "about:blank" || raw.startsWith(INTERNAL_ORIGIN)) return ""
            return NON_ASCII_PCT_REGEX.replace(raw) { match ->
                val seq = match.value
                try {
                    val bytes = ByteArray(seq.length / 3) { i ->
                        seq.substring(i * 3 + 1, i * 3 + 3).toInt(16).toByte()
                    }
                    val decoded = String(bytes, Charsets.UTF_8)
                    if (decoded.any { it == '\uFFFD' || it.code < 0x80 || it.code in 0x80..0x9F }) {
                        seq
                    } else {
                        decoded
                    }
                } catch (_: Exception) {
                    seq
                }
            }
        }
    }

    private lateinit var core: HirariCoreBridge

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        core = HirariCoreBridge(applicationContext)

        val prefs = getSharedPreferences("hirari_prefs", Context.MODE_PRIVATE)
        val contentJs = assets.open("content_inject_mobile.js").bufferedReader().use { it.readText() }
        val startHtmlRaw = assets.open("start_mobile.html").bufferedReader().use { it.readText() }

        setContent {
            var darkTheme by remember { mutableStateOf(prefs.getBoolean("dark_theme", false)) }
            var defaultJs by remember { mutableStateOf(prefs.getBoolean("default_js", true)) }
            var highlightEnabled by remember { mutableStateOf(prefs.getBoolean("highlight", true)) }
            var jsEnabled by remember { mutableStateOf(defaultJs) }
            var readerMode by remember { mutableStateOf<String?>(null) } // null | "horizontal" | "vertical"
            var showSettings by remember { mutableStateOf(false) }

            var currentUrl by remember { mutableStateOf("") }
            var omniboxText by remember { mutableStateOf("") }
            var canGoBack by remember { mutableStateOf(false) }
            var webViewRef by remember { mutableStateOf<WebView?>(null) }
            var lastLivePageHtml by remember { mutableStateOf<String?>(null) }
            var importingData by remember { mutableStateOf(false) }
            var dataReloadTick by remember { mutableIntStateOf(0) }

            var sheetOpen by remember { mutableStateOf(false) }
            var activeLookup by remember { mutableStateOf<LookupResult?>(null) }
            var activeSearchQuery by remember { mutableStateOf<String?>(null) }
            var activeSearchEntries by remember { mutableStateOf<List<DictEntry>>(emptyList()) }

            val scope = rememberCoroutineScope()

            val dataFilePicker = rememberLauncherForActivityResult(
                contract = ActivityResultContracts.OpenMultipleDocuments(),
            ) { uris ->
                if (uris.isEmpty()) return@rememberLauncherForActivityResult
                scope.launch {
                    importingData = true
                    try {
                        val imported = core.importDataFiles(applicationContext, uris)
                        dataReloadTick++
                        val msg = if (imported.isNotEmpty()) {
                            "読み込み完了: ${imported.joinToString(", ")}"
                        } else {
                            "対応ファイル (.dic.zst / .db / .dat) が選択されませんでした"
                        }
                        Toast.makeText(this@MainActivity, msg, Toast.LENGTH_LONG).show()
                    } catch (e: Exception) {
                        Toast.makeText(this@MainActivity, "読み込みエラー: ${e.message}", Toast.LENGTH_LONG).show()
                    } finally {
                        importingData = false
                    }
                }
            }

            fun openDataPicker() {
                dataFilePicker.launch(arrayOf("*/*"))
            }

            fun themedStartHtml(): String =
                if (darkTheme) startHtmlRaw.replace("data-theme=\"kinari\"", "data-theme=\"yodoku\"")
                else startHtmlRaw

            fun handleOmnibox(input: String) {
                val trimmed = input.trim()
                if (trimmed.isEmpty()) return
                val isUrl = !trimmed.contains(' ') && (
                    trimmed.startsWith("http://") ||
                        trimmed.startsWith("https://") ||
                        (trimmed.contains('.') && trimmed.all { it.code < 128 })
                    )
                if (isUrl) {
                    val url = if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
                        trimmed
                    } else {
                        "https://$trimmed"
                    }
                    readerMode = null
                    lastLivePageHtml = null
                    currentUrl = url
                    webViewRef?.loadUrl(url)
                } else {
                    scope.launch {
                        activeLookup = null
                        activeSearchQuery = trimmed
                        activeSearchEntries = core.searchDict(trimmed)
                        sheetOpen = true
                    }
                }
            }

            fun renderAndLoadReader(wv: WebView, rawHtml: String, mode: String) {
                scope.launch {
                    val rendered = core.renderReaderHtml(
                        rawHtml = rawHtml,
                        sourceUrl = currentUrl,
                        vertical = mode == "vertical",
                        darkTheme = darkTheme,
                        fontSizePx = 19,
                    )
                    if (!rendered.isNullOrBlank()) {
                        readerMode = mode
                        wv.loadDataWithBaseURL(INTERNAL_ORIGIN, rendered, "text/html", "utf-8", null)
                    } else {
                        Toast.makeText(
                            this@MainActivity,
                            "リーダーモードで本文を抽出できませんでした",
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
                }
            }

            fun toggleReader(mode: String) {
                val wv = webViewRef ?: return
                if (readerMode == mode) {
                    readerMode = null
                    if (currentUrl.isEmpty()) {
                        wv.loadDataWithBaseURL(INTERNAL_ORIGIN, themedStartHtml(), "text/html", "utf-8", null)
                    } else {
                        wv.loadUrl(currentUrl)
                    }
                    return
                }
                val cached = lastLivePageHtml
                if (readerMode != null && !cached.isNullOrBlank()) {
                    renderAndLoadReader(wv, cached, mode)
                    return
                }
                wv.evaluateJavascript("document.documentElement.outerHTML") { rawJson ->
                    if (rawJson.isNullOrBlank() || rawJson == "null") {
                        Toast.makeText(
                            this@MainActivity,
                            "ページHTMLを取得できませんでした",
                            Toast.LENGTH_SHORT,
                        ).show()
                        return@evaluateJavascript
                    }
                    val rawHtml = try {
                        org.json.JSONArray("[$rawJson]").optString(0)
                    } catch (_: Exception) {
                        ""
                    }
                    if (rawHtml.isBlank()) {
                        Toast.makeText(
                            this@MainActivity,
                            "ページHTMLが空です",
                            Toast.LENGTH_SHORT,
                        ).show()
                        return@evaluateJavascript
                    }
                    lastLivePageHtml = rawHtml
                    renderAndLoadReader(wv, rawHtml, mode)
                }
            }

            HirariTheme(darkTheme = darkTheme) {
                // System Back button / gesture acts as browser back instead of exiting the app
                // (only exits when already on the start page with no back history).
                BackHandler(
                    enabled = showSettings || sheetOpen || readerMode != null || canGoBack || currentUrl.isNotEmpty(),
                ) {
                    when {
                        showSettings -> showSettings = false
                        sheetOpen -> {
                            sheetOpen = false
                            webViewRef?.evaluateJavascript(
                                "window.__hirariClearHighlight && window.__hirariClearHighlight();",
                                null,
                            )
                        }
                        readerMode != null -> {
                            readerMode = null
                            if (currentUrl.isEmpty()) {
                                webViewRef?.loadDataWithBaseURL(
                                    INTERNAL_ORIGIN,
                                    themedStartHtml(),
                                    "text/html",
                                    "utf-8",
                                    null,
                                )
                            } else {
                                webViewRef?.loadUrl(currentUrl)
                            }
                        }
                        webViewRef?.canGoBack() == true -> webViewRef?.goBack()
                        else -> {
                            currentUrl = ""
                            omniboxText = ""
                            lastLivePageHtml = null
                            canGoBack = false
                            webViewRef?.loadDataWithBaseURL(
                                INTERNAL_ORIGIN,
                                themedStartHtml(),
                                "text/html",
                                "utf-8",
                                null,
                            )
                        }
                    }
                }

                // Re-read status whenever data files are imported
                val hasDict = remember(dataReloadTick, showSettings, sheetOpen) { core.hasDictionary() }
                val hasAdblock = remember(dataReloadTick, showSettings) { core.hasAdblock() }
                val tokReady = remember(dataReloadTick, showSettings, sheetOpen) { core.isTokenizerReady() }

                if (showSettings) {
                    SettingsScreen(
                        darkTheme = darkTheme,
                        defaultJsEnabled = defaultJs,
                        hoverHighlight = highlightEnabled,
                        hasDictionary = hasDict,
                        hasAdblock = hasAdblock,
                        tokenizerReady = tokReady,
                        dataDirPath = core.dataDir.absolutePath,
                        importingData = importingData,
                        onImportDataPack = { openDataPicker() },
                        onDarkThemeChange = {
                            darkTheme = it
                            prefs.edit().putBoolean("dark_theme", it).apply()
                        },
                        onDefaultJsChange = {
                            defaultJs = it
                            prefs.edit().putBoolean("default_js", it).apply()
                        },
                        onHighlightChange = {
                            highlightEnabled = it
                            prefs.edit().putBoolean("highlight", it).apply()
                        },
                        onBack = { showSettings = false },
                    )
                } else {
                    Scaffold(
                        topBar = {
                            Surface(color = MaterialTheme.colorScheme.surface) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .statusBarsPadding()
                                        .padding(horizontal = 6.dp, vertical = 6.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    OutlinedTextField(
                                        value = omniboxText,
                                        onValueChange = { omniboxText = it },
                                        placeholder = { Text("URL / 日本語辞書検索") },
                                        singleLine = true,
                                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
                                        keyboardActions = KeyboardActions(onGo = { handleOmnibox(omniboxText) }),
                                        modifier = Modifier.weight(1f),
                                    )
                                    IconButton(onClick = { showSettings = true }) {
                                        Icon(Icons.Default.Settings, contentDescription = "設定")
                                    }
                                }
                            }
                        },
                        bottomBar = {
                            BottomAppBar(containerColor = MaterialTheme.colorScheme.surface) {
                                IconButton(onClick = { webViewRef?.goBack() }) {
                                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                                }
                                IconButton(onClick = { webViewRef?.goForward() }) {
                                    Icon(Icons.AutoMirrored.Filled.ArrowForward, contentDescription = "進む")
                                }
                                IconButton(onClick = { webViewRef?.reload() }) {
                                    Icon(Icons.Default.Refresh, contentDescription = "再読み込み")
                                }
                                TextButton(onClick = {
                                    jsEnabled = !jsEnabled
                                    webViewRef?.reload()
                                }) {
                                    Text(if (jsEnabled) "JS:ON" else "JS:OFF")
                                }
                                TextButton(onClick = { toggleReader("horizontal") }) {
                                    Text(if (readerMode == "horizontal") "横✓" else "横")
                                }
                                TextButton(onClick = { toggleReader("vertical") }) {
                                    Text(if (readerMode == "vertical") "縦✓" else "縦")
                                }
                                IconButton(onClick = { sheetOpen = true }) {
                                    Icon(Icons.AutoMirrored.Filled.MenuBook, contentDescription = "辞書")
                                }
                            }
                        }
                    ) { innerPadding ->
                        AndroidView(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(innerPadding),
                            factory = { ctx ->
                                createHirariWebView(
                                    context = ctx,
                                    contentJs = contentJs,
                                    initialHtml = themedStartHtml(),
                                    isJsEnabled = { jsEnabled },
                                    getCurrentUrl = { currentUrl },
                                    onUrlChanged = { url, backAvailable ->
                                        canGoBack = backAvailable
                                        if (readerMode == null && url != "about:blank" && !url.startsWith(INTERNAL_ORIGIN)) {
                                            currentUrl = url
                                            omniboxText = formatDisplayUrl(url)
                                            lastLivePageHtml = null
                                        } else if (readerMode == null && url.startsWith(INTERNAL_ORIGIN)) {
                                            currentUrl = ""
                                            omniboxText = ""
                                            lastLivePageHtml = null
                                        }
                                    },
                                    onTapLookup = { sentence, offset ->
                                        scope.launch {
                                            val result = core.lookupInContext(sentence, offset)
                                            if (result != null) {
                                                activeLookup = result
                                                activeSearchQuery = null
                                                sheetOpen = true
                                                val themeName = if (darkTheme) "yodoku" else "kinari"
                                                webViewRef?.evaluateJavascript(
                                                    "window.__hirariApplyHighlight && window.__hirariApplyHighlight(${result.matchCharStart}, ${result.matchCharEnd}, '$themeName', $highlightEnabled);",
                                                    null,
                                                )
                                            } else if (!core.hasDictionary() && !core.isTokenizerReady()) {
                                                activeLookup = null
                                                activeSearchQuery = null
                                                sheetOpen = true
                                            }
                                        }
                                    },
                                ).also { webViewRef = it }
                            },
                        )
                    }

                    if (sheetOpen) {
                        DictionarySheet(
                            lookup = activeLookup,
                            searchQuery = activeSearchQuery,
                            searchEntries = activeSearchEntries,
                            hasDataPack = hasDict || tokReady,
                            onImportDataPack = {
                                sheetOpen = false
                                openDataPicker()
                            },
                            onDismiss = {
                                sheetOpen = false
                                webViewRef?.evaluateJavascript("window.__hirariClearHighlight && window.__hirariClearHighlight();", null)
                            },
                        )
                    }
                }
            }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun createHirariWebView(
        context: Context,
        contentJs: String,
        initialHtml: String,
        isJsEnabled: () -> Boolean,
        getCurrentUrl: () -> String,
        onUrlChanged: (String, Boolean) -> Unit,
        onTapLookup: (String, Int) -> Unit,
    ): WebView {
        return WebView(context).apply {
            settings.javaScriptEnabled = true // Needed for Hirari's own tap script; external JS blocked per-tab in shouldInterceptRequest
            settings.domStorageEnabled = true
            settings.builtInZoomControls = true
            settings.displayZoomControls = false

            CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)

            addJavascriptInterface(
                object {
                    @JavascriptInterface
                    fun onTapLookup(sentence: String, charOffset: Int) {
                        onTapLookup(sentence, charOffset)
                    }
                },
                "HirariAndroid",
            )

            if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                WebViewCompat.addDocumentStartJavaScript(this, contentJs, setOf("*"))
            }

            webViewClient = object : WebViewClient() {
                override fun shouldInterceptRequest(
                    view: WebView,
                    request: WebResourceRequest,
                ): WebResourceResponse? {
                    if (request.url.host.equals(INTERNAL_HOST, ignoreCase = true)) {
                        return blockedResponse()
                    }
                    val url = request.url.toString()
                    if (!url.startsWith("http://") && !url.startsWith("https://")) {
                        return super.shouldInterceptRequest(view, request)
                    }
                    val isScript = url.endsWith(".js") || url.contains(".js?")
                    if (!isJsEnabled() && isScript) {
                        return blockedResponse()
                    }
                    val resType = when {
                        request.isForMainFrame -> "document"
                        isScript -> "script"
                        else -> "other"
                    }
                    if (core.shouldBlockRequest(url, getCurrentUrl(), resType)) {
                        return blockedResponse()
                    }
                    return super.shouldInterceptRequest(view, request)
                }

                override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
                    super.doUpdateVisitedHistory(view, url, isReload)
                    if (url != null) {
                        onUrlChanged(url, view.canGoBack())
                    }
                }

                override fun onPageFinished(view: WebView, url: String) {
                    super.onPageFinished(view, url)
                    onUrlChanged(url, view.canGoBack())
                    // Always inject on page finished (idempotent guard inside content_inject_mobile.js)
                    // so local HTML pages (start page, Reader Mode) and live sites all get tap/long-press lookup.
                    view.evaluateJavascript(contentJs, null)
                }
            }

            loadDataWithBaseURL(INTERNAL_ORIGIN, initialHtml, "text/html", "utf-8", null)
        }
    }

    private fun blockedResponse(): WebResourceResponse =
        WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))
}
