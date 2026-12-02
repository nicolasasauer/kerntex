package io.github.nicolasasauer.kerntex

import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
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

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  private var pendingSave: File? = null
  private lateinit var saveLauncher: ActivityResultLauncher<Intent>
  /** Theme chosen in the app (null = follow the system). */
  private var appDark: Boolean? = null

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

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "KernTeXAndroid")
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    applyBackground()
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
