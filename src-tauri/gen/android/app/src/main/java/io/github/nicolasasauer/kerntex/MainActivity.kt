package io.github.nicolasasauer.kerntex

import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import org.json.JSONObject
import kotlin.math.roundToInt

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  private var pendingSave: File? = null
  private lateinit var saveLauncher: ActivityResultLauncher<Intent>
  /** Theme chosen in the app (null = follow the system). */
  private var appDark: Boolean? = null
  /** A ZIP handed to KernTeX by another app, copied into the cache, until the UI takes it. */
  @Volatile private var incoming: String? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // "Save to device": the user picks a place, we copy the exported file there.
    saveLauncher = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
      val src = pendingSave
      pendingSave = null
      val uri = result.data?.data
      if (src == null || uri == null) {
        notifySaved(false, "")
        return@registerForActivityResult
      }
      try {
        contentResolver.openOutputStream(uri, "wt")!!.use { out -> src.inputStream().use { it.copyTo(out) } }
        notifySaved(true, "")
      } catch (e: Exception) {
        notifySaved(false, e.message ?: e.toString())
      }
    }

    receive(intent)

    // Android 15+ always draws apps edge to edge. Keep the web UI clear of the
    // status bar, the navigation bar, display cutouts and the on-screen
    // keyboard by padding the content view with their insets; the padding
    // shows the window background, which follows the light/dark theme.
    val content = findViewById<View>(android.R.id.content)
    applyBackground()
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    receive(intent)
  }

  /** Copies a ZIP from "Open with" / "Share" into the cache and tells the UI. */
  private fun receive(intent: Intent?) {
    if (intent == null) return
    val uri: Uri? = when (intent.action) {
      Intent.ACTION_VIEW -> intent.data
      Intent.ACTION_SEND -> if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_STREAM)
      else -> null
    }
    if (uri == null) return
    Thread {
      try {
        var name = "project.zip"
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
          if (c.moveToFirst()) c.getString(0)?.let { n -> name = n.substringAfterLast('/') }
        }
        if (!name.lowercase().endsWith(".zip")) name += ".zip"
        val dir = File(cacheDir, "incoming").apply { deleteRecursively(); mkdirs() }
        val dest = File(dir, name)
        contentResolver.openInputStream(uri)!!.use { input -> dest.outputStream().use { input.copyTo(it) } }
        incoming = dest.path
        runOnUiThread { webView?.evaluateJavascript("window.__kerntexIncoming && window.__kerntexIncoming()", null) }
      } catch (e: Exception) {
        // Nothing to import; the app opens as usual.
      }
    }.start()
    intent.action = null
  }

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "KernTeXAndroid")
    applyTextZoom(resources.configuration)
  }

  /**
   * Text follows the system font size (Settings → Display → Font size), like in
   * other apps and in the Flutter shell (WCAG 1.4.4). The editor's own font-size
   * setting comes on top of it.
   */
  private fun applyTextZoom(config: Configuration) {
    webView?.settings?.textZoom = (config.fontScale * 100).roundToInt()
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    applyBackground()
    // fontScale is in configChanges: the activity (and the open project) stays, only the text size changes.
    applyTextZoom(newConfig)
    // The activity isn't recreated on a dark-mode switch (uiMode is in
    // configChanges), so the WebView wouldn't notice: tell the UI directly.
    val dark = systemDark()
    webView?.evaluateJavascript("window.__kerntexSystemDark && window.__kerntexSystemDark($dark)", null)
  }

  private fun systemDark(): Boolean =
    (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

  /** Matches --surface in src/app.css, so the bars blend into the toolbar. */
  private fun applyBackground() {
    val dark = appDark ?: systemDark()
    findViewById<View>(android.R.id.content)?.setBackgroundColor(Color.parseColor(if (dark) "#1a1e26" else "#ffffff"))
    window.decorView.setBackgroundColor(Color.parseColor(if (dark) "#1a1e26" else "#ffffff"))
    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.isAppearanceLightStatusBars = !dark
    controller.isAppearanceLightNavigationBars = !dark
  }

  private fun notifySaved(ok: Boolean, error: String) {
    val js = "window.__kerntexSaved && window.__kerntexSaved(${if (ok) "true" else "false"}, ${JSONObject.quote(error)})"
    runOnUiThread { webView?.evaluateJavascript(js, null) }
  }

  /** Only files the app itself exported (cache or data folder) may leave it. */
  private fun ownFile(path: String): File? {
    val f = File(path).canonicalFile
    val roots = listOf(cacheDir.canonicalFile, filesDir.canonicalFile, dataDir.canonicalFile)
    return if (f.isFile && roots.any { f.path.startsWith(it.path + File.separator) }) f else null
  }

  /** Called from the web UI (src/lib/device.ts). */
  inner class Bridge {
    @JavascriptInterface
    fun share(path: String, mime: String, title: String): Boolean {
      val f = ownFile(path) ?: return false
      return try {
        val uri: Uri = FileProvider.getUriForFile(this@MainActivity, "$packageName.fileprovider", f)
        val send = Intent(Intent.ACTION_SEND).apply {
          type = mime
          putExtra(Intent.EXTRA_STREAM, uri)
          putExtra(Intent.EXTRA_TITLE, f.name)
          addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runOnUiThread { startActivity(Intent.createChooser(send, title)) }
        true
      } catch (e: Exception) {
        false
      }
    }

    @JavascriptInterface
    fun saveAs(path: String, mime: String, name: String): Boolean {
      val f = ownFile(path) ?: return false
      val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = mime
        putExtra(Intent.EXTRA_TITLE, name)
      }
      return try {
        pendingSave = f
        runOnUiThread { saveLauncher.launch(intent) }
        true
      } catch (e: ActivityNotFoundException) {
        pendingSave = null
        false
      }
    }

    /** The system's dark mode (the UI's "follow system" theme). */
    @JavascriptInterface
    fun systemDark(): Boolean = this@MainActivity.systemDark()

    /** Path of a ZIP another app handed over ("" if none); taken once. */
    @JavascriptInterface
    fun takeIncoming(): String {
      val p = incoming ?: return ""
      incoming = null
      return p
    }

    /** "light", "dark" or "system": colours of the status and navigation bars. */
    @JavascriptInterface
    fun setTheme(theme: String) {
      appDark = when (theme) {
        "dark" -> true
        "light" -> false
        else -> null
      }
      runOnUiThread { applyBackground() }
    }
  }
}
