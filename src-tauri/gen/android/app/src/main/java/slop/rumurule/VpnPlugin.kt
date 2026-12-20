package slop.rumurule

import android.app.Activity
import android.app.WallpaperManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Base64
import app.tauri.annotation.Command
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import androidx.core.content.FileProvider
import androidx.core.view.WindowInsetsControllerCompat
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Bridge between the Rust connection flow and [RumuVpnService].
 *
 * The first session needs the system consent dialog; the answer arrives
 * asynchronously, so the command resolves once the user has replied.
 */
class VpnPlugin(private val host: Activity) : Plugin(host) {
  private fun activity(): Activity = PluginManager.activity ?: host

  private companion object {
    /** How long the interface gets to come up before the connect fails. */
    const val INTERFACE_TIMEOUT_MS = 5000L
    const val INTERFACE_POLL_MS = 20L
  }

  @Command
  fun start(invoke: Invoke) {
    val activity = activity()
    val consent = VpnService.prepare(activity)
    if (consent == null) {
      open(activity, invoke)
      return
    }
    PluginManager.startActivityForResult(consent) { result ->
      if (result.resultCode == Activity.RESULT_OK) {
        open(activity, invoke)
      } else {
        invoke.reject("vpn consent denied")
      }
    }
  }

  /**
   * Start the service and answer with the interface descriptor the bridge
   * reads. The service establishes the interface on the main thread, which is
   * exactly the thread this command runs on, so the wait has to happen
   * elsewhere or the interface would never come up.
   */
  private fun open(activity: Activity, invoke: Invoke) {
    RumuVpnService.start(activity)
    Thread {
      val deadline = SystemClock.uptimeMillis() + INTERFACE_TIMEOUT_MS
      var fd: Int? = null
      while (fd == null && SystemClock.uptimeMillis() < deadline) {
        fd = RumuVpnService.fd()
        if (fd == null) SystemClock.sleep(INTERFACE_POLL_MS)
      }
      val descriptor = fd
      activity.runOnUiThread {
        if (descriptor != null) {
          invoke.resolve(JSObject().put("fd", descriptor))
        } else {
          invoke.reject("vpn interface did not come up")
        }
      }
    }.start()
  }

  /** Launchable apps, which is the list the per-app filter shows. */
  @Command
  fun apps(invoke: Invoke) {
    val activity = activity()
    val manager = activity.packageManager
    // Reading every launcher icon and encoding it takes seconds on a full phone; keep it off the UI thread so the page can open and show its loader instead of freezing.
    Thread {
      val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
      val seen = HashSet<String>()
      val entries = manager.queryIntentActivities(intent, 0)
        .mapNotNull { info ->
          val packageName = info.activityInfo.packageName
          if (!seen.add(packageName)) null
          else Triple(packageName, info.loadLabel(manager).toString(), iconData(info, manager))
        }
        .sortedBy { it.second.lowercase() }
      val list = JSArray()
      for ((packageName, label, icon) in entries) {
        list.put(
          JSObject()
            .put("package", packageName)
            .put("label", label)
            .put("icon", icon ?: ""),
        )
      }
      activity.runOnUiThread { invoke.resolve(JSObject().put("apps", list)) }
    }.start()
  }

  /** The wallpaper-derived accent and the current night mode. */
  @Command
  fun theme(invoke: Invoke) {
    val activity = activity()
    val dark =
      (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    invoke.resolve(JSObject().put("accent", systemAccent(activity)).put("dark", dark))
  }

  /**
   * Material You accent: the system tonal palette follows the wallpaper and the
   * user's theme, unlike a fixed brand colour. Older releases fall back to the
   * wallpaper's own primary colour.
   */
  private fun systemAccent(activity: Activity): String {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      for (tone in intArrayOf(android.R.color.system_accent1_500, android.R.color.system_accent1_600)) {
        try {
          return hex(activity.getColor(tone))
        } catch (_: Throwable) {
          // The overlay may not provide this tone; try the next one.
        }
      }
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
      try {
        val colors = WallpaperManager.getInstance(activity)
          .getWallpaperColors(WallpaperManager.FLAG_SYSTEM)
        val color = colors?.primaryColor ?: colors?.secondaryColor
        if (color != null) return hex(color.toArgb())
      } catch (_: Throwable) {
        // Wallpaper access is optional.
      }
    }
    return "#4f6d8f"
  }

  private fun hex(color: Int): String = String.format("#%06x", 0xFFFFFF and color)

  /** Model and OS version for the About screen. */
  @Command
  fun device(invoke: Invoke) {
    invoke.resolve(
      JSObject()
        .put("manufacturer", Build.MANUFACTURER)
        .put("model", Build.MODEL)
        .put("release", Build.VERSION.RELEASE)
        .put("sdk", Build.VERSION.SDK_INT),
    )
  }

  /** Keeps status and navigation bar icons readable in either app theme. */
  @Command
  fun bars(invoke: Invoke) {
    val args = invoke.parseArgs(BarsArgs::class.java)
    val window = activity().window
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = !args.dark
    controller.isAppearanceLightNavigationBars = !args.dark
    invoke.resolve()
  }

  /** Opens provider links outside the app, where they belong. */
  @Command
  fun open(invoke: Invoke) {
    val args = invoke.parseArgs(OpenArgs::class.java)
    val url = args.url.trim()
    val parsed = Uri.parse(url)
    val scheme = parsed.scheme?.lowercase()
    if (scheme != "https" && scheme != "http" && scheme != "tg") {
      invoke.reject("unsupported link")
      return
    }
    try {
      val activity = activity()
      val intent = Intent(Intent.ACTION_VIEW, parsed)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      if (scheme == "http" || scheme == "https") {
        // Web links belong in the default browser, not in an implicit chooser or in this app.
        val browser = defaultBrowser(activity)
        if (browser == null) {
          invoke.reject("no browser found")
          return
        }
        intent.setPackage(browser)
        if (activity.packageManager.resolveActivity(intent, PackageManager.MATCH_DEFAULT_ONLY) == null) {
          invoke.reject("no browser found")
          return
        }
      }
      activity.startActivity(intent)
      invoke.resolve()
    } catch (error: Throwable) {
      invoke.reject(error.message ?: "no app handles this link")
    }
  }

  /** The system default browser: the resolved https handler, or the first browser that handles https. */
  private fun defaultBrowser(activity: Activity): String? {
    val probe = Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com"))
      .addCategory(Intent.CATEGORY_BROWSABLE)
    val manager = activity.packageManager
    val resolved = manager.resolveActivity(probe, PackageManager.MATCH_DEFAULT_ONLY)
      ?.activityInfo?.packageName
        ?.takeIf { it != activity.packageName && it != "android" }
    if (resolved != null) return resolved
    return manager.queryIntentActivities(probe, PackageManager.MATCH_DEFAULT_ONLY)
      .firstOrNull { it.activityInfo.packageName != activity.packageName && it.activityInfo.packageName != "android" }
      ?.activityInfo?.packageName
  }

  /** Opens the system package installer for a verified update, or its one-time permission screen. */
  @Command
  fun install(invoke: Invoke) {
    val activity = activity()
    val args = invoke.parseArgs(InstallArgs::class.java)
    if (
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
        !activity.packageManager.canRequestPackageInstalls()
    ) {
      try {
        val settings = Intent(
          Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
          Uri.parse("package:${activity.packageName}"),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity.startActivity(settings)
      } catch (_: Throwable) {
      }
      invoke.resolve(JSObject().put("needsPermission", true))
      return
    }
    try {
      val file = File(args.path)
      if (!file.isFile) {
        invoke.reject("update file is missing")
        return
      }
      val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
      val intent = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
      intent.clipData = android.content.ClipData.newRawUri("", uri)
      activity.startActivity(intent)
      invoke.resolve(JSObject().put("needsPermission", false))
    } catch (error: Throwable) {
      invoke.reject(error.message ?: "cannot open the package installer")
    }
  }

  /** A small PNG of the launcher icon, ready for an <img> data URL. */
  private fun iconData(info: ResolveInfo, manager: PackageManager): String? =
    try {
      val drawable = info.loadIcon(manager)
      val size = 96
      val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
      val canvas = Canvas(bitmap)
      drawable.setBounds(0, 0, size, size)
      drawable.draw(canvas)
      val bytes = ByteArrayOutputStream()
      bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes)
      Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP)
    } catch (_: Throwable) {
      null
    }

  @Command
  fun stop(invoke: Invoke) {
    RumuVpnService.stop(activity())
    invoke.resolve()
  }
}

/** Arguments for [VpnPlugin.open]. */
data class OpenArgs(val url: String = "")

/** Arguments for [VpnPlugin.install]. */
data class InstallArgs(val path: String = "")

/** Arguments for [VpnPlugin.bars]. */
data class BarsArgs(val dark: Boolean = false)
