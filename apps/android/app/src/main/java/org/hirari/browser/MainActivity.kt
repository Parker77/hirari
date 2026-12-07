package org.hirari.browser

import android.annotation.SuppressLint
import android.content.Context
import android.os.Bundle
import android.webkit.*
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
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
            var webViewRef by remember { mutableStateOf<WebView?>(null) }

            var sheetOpen by remember { mutableStateOf(false) }
            var activeLookup by remember { mutableStateOf<LookupResult?>(null) }
            var activeSearchQuery by remember { mutableStateOf<String?>(null) }
            var activeSearchEntries by remember { mutableStateOf<List<DictEntry>>(emptyList()) }

            val scope = rememberCoroutineScope()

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

            fun toggleReader(mode: String) {
                val wv = webViewRef ?: return
                if (readerMode == mode) {
                    readerMode = null
                    if (currentUrl.isEmpty()) {
                        wv.loadDataWithBaseURL("about:blank", themedStartHtml(), "text/html", "utf-8", null)
                    } else {
                        wv.loadUrl(currentUrl)
                    }
                    return
                }
                wv.evaluateJavascript("document.documentElement.outerHTML") { rawJson ->
                    scope.launch {
                        // Unescape JS string returned by evaluateJavascript
                        val rawHtml = org.json.JSONArray("[$rawJson]").optString(0)
                        val rendered = core.renderReaderHtml(
                            rawHtml = rawHtml,
                            sourceUrl = currentUrl,
                            vertical = mode == "vertical",
                            darkTheme = darkTheme,
                            fontSizePx = 19,
                        )
                        if (rendered != null) {
                            readerMode = mode
                            wv.loadDataWithBaseURL("about:blank", rendered, "text/html", "utf-8", null)
                        }
                    }
                }
            }

            HirariTheme(darkTheme = darkTheme) {
                if (showSettings) {
                    SettingsScreen(
                        darkTheme = darkTheme,
                        defaultJsEnabled = defaultJs,
                        hoverHighlight = highlightEnabled,
                        hasDictionary = core.hasDictionary(),
                        hasAdblock = core.hasAdblock(),
                        tokenizerReady = core.isTokenizerReady(),
                        dataDirPath = core.dataDir.absolutePath,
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
                                TextButton(onClick = { toggleReader("vertical") }) {
                                    Text(if (readerMode == "vertical") "縦✓" else "縦")
                                }
                                TextButton(onClick = { toggleReader("horizontal") }) {
                                    Text(if (readerMode == "horizontal") "横✓" else "横")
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
                                    onUrlChanged = { url ->
                                        if (readerMode == null && url != "about:blank") {
                                            currentUrl = url
                                            omniboxText = url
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
        onUrlChanged: (String) -> Unit,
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

                override fun onPageFinished(view: WebView, url: String) {
                    super.onPageFinished(view, url)
                    onUrlChanged(url)
                    if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                        view.evaluateJavascript(contentJs, null)
                    }
                }
            }

            loadDataWithBaseURL("about:blank", initialHtml, "text/html", "utf-8", null)
        }
    }

    private fun blockedResponse(): WebResourceResponse =
        WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))
}
