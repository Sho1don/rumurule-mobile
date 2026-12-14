package slop.rumurule

import android.util.Log
import org.json.JSONObject

/**
 * JNI bridge to the headless session in the Rust core.
 *
 * The Quick Settings tile has no webview, so this is the only path from the
 * Android service to the same core and userspace bridge the window uses.
 */
object NativeSession {
  @Volatile private var loaded = false
  @Volatile private var failure: Throwable? = null

  /** Load the JNI library on first use so a broken or missing build cannot crash a service while it initializes. */
  @Synchronized
  private fun load(): Boolean {
    if (loaded) return true
    if (failure != null) return false
    return try {
      System.loadLibrary("rumurule")
      loaded = true
      true
    } catch (error: Throwable) {
      failure = error
      false
    }
  }

  private fun loadError(): String = failure?.message ?: "native library is not loaded"

  @JvmStatic
  external fun start(dataDir: String, nativeLibDir: String, fd: Int): String

  @JvmStatic
  external fun stop(): String

  @JvmStatic
  external fun status(): String

  @JvmStatic
  external fun stopWindow(): String

  @JvmStatic
  external fun prepared(dataDir: String): String

  /** Parsed reply from the native side. */
  data class State(
    val ok: Boolean,
    val running: Boolean,
    val id: String?,
    val name: String?,
    val since: Long?,
    val error: String?,
  ) {
    companion object {
      fun parse(raw: String): State =
        try {
          val root = JSONObject(raw)
          val status = root.optJSONObject("status")
          fun text(source: JSONObject?, key: String): String? {
            if (source == null || source.isNull(key)) return null
            return source.optString(key).takeIf { it.isNotEmpty() && it != "null" }
          }
          State(
            ok = root.optBoolean("ok", false),
            running = status?.optBoolean("running", false) ?: false,
            id = text(status, "id") ?: text(root, "id"),
            name = text(status, "name") ?: text(root, "name"),
            since =
              if (status != null && status.has("since") && !status.isNull("since")) {
                status.optLong("since")
              } else {
                null
              },
            error = text(root, "error"),
          )
        } catch (error: Exception) {
          State(false, false, null, null, null, error.message)
        }
    }
  }

  fun readStatus(): State =
    try {
      if (!load()) State(false, false, null, null, null, loadError())
      else State.parse(status())
    } catch (error: Throwable) {
      State(false, false, null, null, null, error.message)
    }

  fun readPrepared(dataDir: String): State =
    try {
      if (!load()) State(false, false, null, null, null, loadError())
      else State.parse(prepared(dataDir))
    } catch (error: Throwable) {
      State(false, false, null, null, null, error.message)
    }

  /** Never let a missing or broken native library take down a service. */
  fun statusSafe(): State = readStatus()

  fun preparedSafe(dataDir: String): State = readPrepared(dataDir)

  /** Stop a session owned by the window; false when its runtime is gone. */
  fun stopWindowSafe(): Boolean =
    try {
      if (!load()) false else State.parse(stopWindow()).ok
    } catch (error: Throwable) {
      Log.e("RumuRule", "tile: stopWindow failed", error)
      false
    }
}
