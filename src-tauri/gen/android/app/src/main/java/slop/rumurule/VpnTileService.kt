package slop.rumurule

import android.app.PendingIntent
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * The Control Center / Quick Settings tile.
 *
 * A tile click never opens the window: the service starts a headless session with the profile the window prepared, and the subtitle shows which server is live.
 * A session started in the app is stopped in place through its registered handle, and opening the window is only the fallback when that runtime is gone.
 */
class VpnTileService : TileService() {
  override fun onStartListening() {
    refresh()
  }

  override fun onClick() {
    val state = NativeSession.statusSafe()
    when {
      state.running -> stopTile()
      RumuVpnService.active() -> {
        // The window owns this session: stop its core and bridge, then close the interface; opening the app is only the fallback.
        if (NativeSession.stopWindowSafe()) {
          stopTile()
        } else {
          openApp()
        }
      }
      else -> {
        // Nothing prepared means there is no server to connect to yet.
        if (NativeSession.preparedSafe(applicationInfo.dataDir).name == null) {
          openApp()
          return
        }
        startTile()
      }
    }
    refresh()
    // The core takes a moment to bind its ports; refresh the subtitle once it had time to come up.
    Handler(Looper.getMainLooper()).postDelayed({ refresh() }, 1500)
  }

  private fun startTile() {
    val consent = VpnService.prepare(this)
    if (consent != null) {
      // The first session needs the system dialog; only the window can show it.
      open(consent)
      return
    }
    RumuVpnService.startTile(this)
  }

  private fun stopTile() {
    startService(
      Intent(this, RumuVpnService::class.java).setAction(RumuVpnService.ACTION_STOP),
    )
  }

  private fun openApp() {
    open(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
  }

  private fun open(intent: Intent) {
    if (Build.VERSION.SDK_INT >= 34) {
      val pending =
        PendingIntent.getActivity(
          this,
          0,
          intent,
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      startActivityAndCollapse(pending)
    } else {
      @Suppress("DEPRECATION")
      startActivityAndCollapse(intent)
    }
  }

  private fun refresh() {
    val tile = qsTile ?: return
    val state = NativeSession.statusSafe()
    val prepared = NativeSession.preparedSafe(applicationInfo.dataDir)
    val inApp = RumuVpnService.active()
    val active = state.running || inApp

    tile.state = if (active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    // While the tunnel is up the server is the useful name; otherwise the tile is just the app entry point.
    val server = state.name ?: prepared.name
    tile.label = if (active) server ?: "RumuRule" else "RumuRule"
    if (Build.VERSION.SDK_INT >= 29) {
      tile.subtitle =
        when {
          state.running -> "Connected"
          inApp -> "Connected in app"
          else -> ""
        }
    }
    if (Build.VERSION.SDK_INT >= 30) {
      tile.stateDescription =
        when {
          state.running -> "Connected to ${state.name ?: "the server"}"
          inApp -> "Connected in RumuRule"
          else -> "Disconnected"
        }
    }
    tile.updateTile()
  }
}
