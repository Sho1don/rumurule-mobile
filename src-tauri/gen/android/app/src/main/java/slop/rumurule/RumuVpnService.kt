package slop.rumurule

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.service.quicksettings.TileService
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Captures the device traffic for the duration of a session.
 *
 * Android shows its key icon only for an interface that exists, and the
 * interface exists only while this service holds it, so the same descriptor
 * that lights the icon is the one the userspace bridge reads. Routes and DNS
 * belong here too: the app has no way to add them from userspace.
 *
 * Two owners are possible: the window starts the interface and lets its Rust
 * session drive the bridge, while the Quick Settings tile asks this service to
 * start a headless session instead. Both are foreground services, so the
 * process survives after the window goes away.
 */
class RumuVpnService : VpnService() {
  private var tun: ParcelFileDescriptor? = null
  private var foreground = false

  /** True while the tile, rather than the window, owns the session. */
  @Volatile private var tileSession = false

  /** Bumped whenever the owner changes or a session stops, so threads from an older session can tell they are stale. */
  @Volatile private var generation = 0
  private var monitor: Thread? = null

  /** Invalidate the current session's start/monitor threads; sleepers notice on their next wake-up and exit. */
  private fun invalidateSession() {
    generation += 1
    monitor?.interrupt()
    monitor = null
  }

  override fun onCreate() {
    super.onCreate()
    live = this
    createChannel()
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // The system can recreate the service with a null intent after killing the process. Nothing drives the interface in that state (no window, no tile, no core), so bringing one up would only black-hole traffic: stop and wait for a real start request.
    if (intent == null) {
      stopSession()
      return START_NOT_STICKY
    }
    when (intent.action) {
      ACTION_STOP -> stopSession()
      ACTION_START -> startTile()
      else -> startWindow()
    }
    return START_NOT_STICKY
  }

  /** The window's Rust session drives the bridge itself. */
  private fun startWindow() {
    // The window takes over from the tile: invalidate its start/monitor threads and stop the headless core they drive, so the two never race for the proxy ports.
    invalidateSession()
    tileSession = false
    try {
      NativeSession.stop()
    } catch (_: Throwable) {
    }
    if (!ensureInterface()) {
      stopSelf()
      return
    }
    enterForeground(preparedName(), tile = false)
    refreshTile()
  }

  /** The tile asks the native core to run the whole session. */
  private fun startTile() {
    if (!ensureInterface()) {
      stopSelf()
      return
    }
    invalidateSession()
    tileSession = true
    val session = generation
    enterForeground(preparedName(), tile = true)
    refreshTile()

    Thread {
      val fd = duplicate()
      if (fd == null) {
        fail("the interface is not ready", session)
        return@Thread
      }
      val raw =
        try {
          NativeSession.start(
            applicationInfo.dataDir,
            applicationInfo.nativeLibraryDir,
            fd,
          )
        } catch (error: Throwable) {
          try {
            ParcelFileDescriptor.adoptFd(fd).close()
          } catch (_: Throwable) {
          }
          fail(error.message ?: "the native core is unavailable", session)
          return@Thread
        }
      val state = NativeSession.State.parse(raw)
      if (session != generation) {
        // The window or a stop took over while the headless core was starting; drop it rather than leave two cores behind.
        try {
          NativeSession.stop()
        } catch (_: Throwable) {
        }
        return@Thread
      }
      if (!state.ok || !state.running) {
        fail(state.error ?: "could not start the tunnel", session)
        return@Thread
      }
      updateNotification(state.name, tile = true)
      monitorSession(session)
    }.start()
  }

  /** Stop a tile session as soon as its core or bridge disappears. */
  private fun monitorSession(session: Int) {
    monitor?.interrupt()
    monitor =
      Thread {
          var misses = 0
          while (tileSession && session == generation) {
            SystemClock.sleep(2000)
            if (!tileSession || session != generation) return@Thread
            if (NativeSession.statusSafe().running) {
              misses = 0
              continue
            }
            // The window may be taking the interface over right now; only a second miss means the session really died.
            misses += 1
            if (misses >= 2) {
              fail("the tunnel stopped", session)
              return@Thread
            }
          }
        }
        .also { it.start() }
  }

  private fun fail(message: String, session: Int? = null) {
    if (session != null && session != generation) return
    try {
      NativeSession.stop()
    } catch (_: Throwable) {
    }
    Handler(Looper.getMainLooper()).post {
      if (session != null && session != generation) return@post
      Toast.makeText(this, message, Toast.LENGTH_LONG).show()
      stopSession()
    }
  }

  private fun stopSession() {
    tileSession = false
    invalidateSession()
    try {
      NativeSession.stop()
    } catch (_: Throwable) {
    }
    close()
    if (foreground) {
      stopForeground(STOP_FOREGROUND_REMOVE)
      foreground = false
    }
    refreshTile()
    stopSelf()
  }

  /** Ask SystemUI to rebind the tile so its label follows the session. */
  private fun refreshTile() {
    try {
      TileService.requestListeningState(
        this,
        ComponentName(this, VpnTileService::class.java),
      )
    } catch (_: Throwable) {
    }
  }

  private fun ensureInterface(): Boolean {
    if (tun != null) return true
    val builder =
      Builder()
        .setSession("RumuRule")
        .setMtu(MTU)
        .addAddress(TUN_ADDRESS, TUN_PREFIX)
        .addRoute("0.0.0.0", 0)
        .addDnsServer(TUN_DNS)
    // The core reaches the server from this process; sending its own sockets back into the interface would route every connection into itself.
    try {
      builder.addDisallowedApplication(packageName)
    } catch (_: Exception) {
    }
    applyAppFilter(builder)
    tun = builder.establish()
    return tun != null
  }

  /**
   * Restricts the interface to the packages picked in Settings. The selection
   * lives in settings.json, so the tile path reads the same rules as the window.
   */
  private fun applyAppFilter(builder: Builder) {
    val (mode, packages) = readAppFilter()
    if (mode == "off" || packages.isEmpty()) return
    for (name in packages) {
      if (name == packageName) continue
      try {
        if (mode == "only") builder.addAllowedApplication(name)
        else if (mode == "bypass") builder.addDisallowedApplication(name)
      } catch (_: Exception) {
        // An app removed since it was picked must not break the session.
      }
    }
  }

  private fun readAppFilter(): Pair<String, List<String>> =
    try {
      val json = JSONObject(File(applicationInfo.dataDir, "settings.json").readText())
      val array = json.optJSONArray("apps") ?: JSONArray()
      val packages = buildList {
        for (index in 0 until array.length()) add(array.getString(index))
      }
      json.optString("appMode", "off") to packages
    } catch (_: Throwable) {
      "off" to emptyList()
    }

  /** Called when the user revokes the VPN from the system settings. */
  override fun onRevoke() {
    stopSession()
  }

  /**
   * A duplicate of the interface descriptor, owned by the caller.
   *
   * The bridge closes its copy when it stops; this service keeps its own so a
   * cancelled session still takes the interface down with it.
   */
  private fun duplicate(): Int? =
    try {
      tun?.dup()?.detachFd()
    } catch (_: Exception) {
      null
    }

  private fun close() {
    try {
      tun?.close()
    } catch (_: Exception) {
    }
    tun = null
  }

  private fun preparedName(): String? =
    try {
      NativeSession.readPrepared(applicationInfo.dataDir).name
    } catch (_: Throwable) {
      null
    }

  private fun createChannel() {
    if (Build.VERSION.SDK_INT < 26) return
    val manager = getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(
      NotificationChannel(CHANNEL, "VPN", NotificationManager.IMPORTANCE_LOW),
    )
  }

  private fun enterForeground(name: String?, tile: Boolean) {
    if (!foreground) {
      startForeground(NOTIFICATION_ID, notification(name, tile))
      foreground = true
    } else {
      updateNotification(name, tile)
    }
  }

  private fun updateNotification(name: String?, tile: Boolean) {
    val manager = NotificationManagerCompat.from(this)
    if (manager.areNotificationsEnabled()) {
      manager.notify(NOTIFICATION_ID, notification(name, tile))
    }
  }

  private fun notification(name: String?, tile: Boolean): Notification {
    val open =
      PendingIntent.getActivity(
        this,
        0,
        Intent(this, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
    val builder =
      NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_rumurule_shield)
        .setContentTitle("RumuRule")
        .setContentText(if (name != null) "Connected to $name" else "VPN active")
        .setContentIntent(open)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setCategory(NotificationCompat.CATEGORY_SERVICE)
        .setPriority(NotificationCompat.PRIORITY_LOW)

    // Only a tile-owned session can be stopped from here; a window session closes from the app, which stops its core.
    if (tile) {
      val stop =
        PendingIntent.getService(
          this,
          1,
          Intent(this, RumuVpnService::class.java).setAction(ACTION_STOP),
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      builder.addAction(0, "Disconnect", stop)
    }
    return builder.build()
  }

  override fun onDestroy() {
    tileSession = false
    invalidateSession()
    try {
      NativeSession.stop()
    } catch (_: Throwable) {
    }
    close()
    if (live === this) live = null
    super.onDestroy()
  }

  companion object {
    const val MTU = 1500
    private const val TUN_ADDRESS = "10.7.0.2"
    private const val TUN_PREFIX = 24

    /** Any resolver works: the bridge answers every query from its own pool. */
    private const val TUN_DNS = "1.1.1.1"
    const val ACTION_START = "slop.rumurule.action.START"
    const val ACTION_STOP = "slop.rumurule.action.STOP"
    private const val NOTIFICATION_ID = 41
    private const val CHANNEL = "vpn"

    @Volatile
    private var live: RumuVpnService? = null

    /** The descriptor for the bridge, or null while the interface is coming up. */
    fun fd(): Int? = live?.duplicate()

    /** Whether either owner currently holds an interface. */
    fun active(): Boolean = live?.tun != null

    /** Start the service for the window's Rust session. */
    fun start(context: Context) {
      context.startService(Intent(context, RumuVpnService::class.java))
    }

    /** Start a headless session for the Quick Settings tile. */
    fun startTile(context: Context) {
      val intent = Intent(context, RumuVpnService::class.java).setAction(ACTION_START)
      if (Build.VERSION.SDK_INT >= 26) {
        context.startForegroundService(intent)
      } else {
        context.startService(intent)
      }
    }

    fun stop(context: Context) {
      val intent = Intent(context, RumuVpnService::class.java).setAction(ACTION_STOP)
      context.startService(intent)
    }
  }
}
