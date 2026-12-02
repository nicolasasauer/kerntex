package io.github.nicolasasauer.kerntex

import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Android 15+ always draws apps edge to edge. Keep the web UI clear of the
    // status bar, the navigation bar, display cutouts and the on-screen
    // keyboard by padding the content view with their insets; the padding
    // shows the window background, which follows the light/dark theme.
    val content = findViewById<View>(android.R.id.content)
    applyBackground(content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    applyBackground(findViewById(android.R.id.content))
  }

  private fun isDark(): Boolean =
    (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

  /** Matches --surface in src/app.css, so the bars blend into the toolbar. */
  private fun applyBackground(content: View) {
    val dark = isDark()
    content.setBackgroundColor(if (dark) Color.parseColor("#1a1e26") else Color.parseColor("#ffffff"))
    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.isAppearanceLightStatusBars = !dark
    controller.isAppearanceLightNavigationBars = !dark
  }
}
