package com.forgedock.node.mesh

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.forgedock.node.EngineMode
import com.forgedock.node.NodeConfig
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.exec.AndroidToolExecutor
import com.forgedock.node.shizuku.ShizukuManager
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import java.net.URLEncoder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

class MeshClientService : Service() {

    companion object {
        const val ACTION_START = "com.forgedock.node.START"
        const val ACTION_STOP = "com.forgedock.node.STOP"
        private const val CH_ID = "forgedock_mesh_channel"
        private const val NOTIF_ID = 1001
        const val A11Y_COMPONENT =
            "com.forgedock.node/com.forgedock.node.a11y.ForgeDockAccessibilityService"
        private const val ON_DEMAND_IDLE_MS = 60_000L

        private val _status = MutableStateFlow("Disconnected")
        val status: StateFlow<String> = _status

        private val _running = MutableStateFlow(false)
        val running: StateFlow<Boolean> = _running

        private val _logs = MutableStateFlow("Ready.\n")
        val logs: StateFlow<String> = _logs

        private val lastA11yUseMs = AtomicLong(0L)

        fun markA11yUsed() {
            lastA11yUseMs.set(System.currentTimeMillis())
        }

        fun appendLog(msg: String) {
            val ts = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
            val next = "[$ts] $msg\n" + _logs.value
            _logs.value = next.take(4000)
        }

        fun setAccessibilityEnabled(context: Context, enable: Boolean): Boolean {
            val hasWss = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.WRITE_SECURE_SETTINGS
            ) == PackageManager.PERMISSION_GRANTED
            if (hasWss) {
                return runCatching {
                    val cur = Settings.Secure.getString(
                        context.contentResolver,
                        Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES
                    ).orEmpty()
                    val parts = cur.split(":").map { it.trim() }.filter { it.isNotEmpty() }.toMutableList()
                    if (enable) {
                        if (!parts.contains(A11Y_COMPONENT)) parts.add(A11Y_COMPONENT)
                    } else {
                        parts.removeAll { it == A11Y_COMPONENT }
                    }
                    val next = parts.joinToString(":")
                    Settings.Secure.putString(
                        context.contentResolver,
                        Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
                        next
                    )
                    if (enable) {
                        Settings.Secure.putInt(context.contentResolver, Settings.Secure.ACCESSIBILITY_ENABLED, 1)
                    } else if (next.isEmpty()) {
                        Settings.Secure.putInt(context.contentResolver, Settings.Secure.ACCESSIBILITY_ENABLED, 0)
                    }
                    true
                }.getOrDefault(false)
            }

            val sz = ShizukuManager.ensureBound(context) ?: return false
            return runCatching {
                val cmd = if (enable) {
                    "CUR=\$(settings get secure enabled_accessibility_services); " +
                        "if [ \"\$CUR\" = \"null\" ] || [ -z \"\$CUR\" ]; then NEW='$A11Y_COMPONENT'; " +
                        "elif echo \"\$CUR\" | grep -q '$A11Y_COMPONENT'; then NEW=\"\$CUR\"; " +
                        "else NEW=\"\$CUR:$A11Y_COMPONENT\"; fi; " +
                        "settings put secure enabled_accessibility_services \"\$NEW\"; " +
                        "settings put secure accessibility_enabled 1"
                } else {
                    "CUR=\$(settings get secure enabled_accessibility_services); " +
                        "NEW=\$(echo \"\$CUR\" | tr ':' '\\n' | grep -v '^$A11Y_COMPONENT\$' | paste -sd ':' -); " +
                        "settings put secure enabled_accessibility_services \"\$NEW\""
                }
                sz.execShell(cmd, 4)
                true
            }.getOrDefault(false)
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var connectJob: Job? = null
    @Volatile
    private var activeWs: WebSocket? = null
    @Volatile
    private var activeClosedSignal: CompletableDeferred<Unit>? = null
    private lateinit var executor: AndroidToolExecutor
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private val httpClient by lazy {
        OkHttpClient.Builder()
            .pingInterval(15, TimeUnit.SECONDS)
            .connectTimeout(10, TimeUnit.SECONDS)
            .writeTimeout(10, TimeUnit.SECONDS)
            .readTimeout(0, TimeUnit.MILLISECONDS)
            .build()
    }

    override fun onCreate() {
        super.onCreate()
        executor = AndroidToolExecutor(applicationContext)
        createNotificationChannel()
        registerNetworkMonitor()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopMesh()
            stopSelf()
            return START_NOT_STICKY
        }
        startForeground(NOTIF_ID, buildNotification("Connecting to Hub..."))
        startMeshLoop()
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        executor.releaseVirtualDisplay()
        unregisterNetworkMonitor()
        stopMesh()
        scope.cancel()
        super.onDestroy()
    }

    private fun registerNetworkMonitor() {
        runCatching {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val req = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .build()
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    if (_running.value && activeWs == null) {
                        appendLog("Network available, triggering reconnect...")
                    }
                }

                override fun onLost(network: Network) {
                    if (_running.value) {
                        appendLog("Network lost, resetting stale socket...")
                        activeWs?.cancel()
                        activeClosedSignal?.complete(Unit)
                    }
                }
            }
            cm.registerNetworkCallback(req, cb)
            networkCallback = cb
        }
    }

    private fun unregisterNetworkMonitor() {
        val cb = networkCallback ?: return
        runCatching {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            cm.unregisterNetworkCallback(cb)
        }
        networkCallback = null
    }

    private fun maintainAccessibilityPolicy() {
        val cfg = NodeConfig.load(applicationContext)
        if (cfg.engineMode == EngineMode.SHIZUKU_ONLY) return

        if (cfg.onDemandA11y) {
            if (ForgeDockAccessibilityService.instance != null) {
                val last = lastA11yUseMs.get()
                val idleMs = if (last > 0L) System.currentTimeMillis() - last else ON_DEMAND_IDLE_MS
                if (idleMs >= ON_DEMAND_IDLE_MS) {
                    if (setAccessibilityEnabled(applicationContext, false)) {
                        appendLog("On-demand Accessibility idle 60s -> OFF (stealth)")
                    }
                }
            }
            return
        }

        if (ForgeDockAccessibilityService.instance == null) {
            if (setAccessibilityEnabled(applicationContext, true)) {
                appendLog("Self-healed Accessibility Service")
            }
        }
    }

    private fun startMeshLoop() {
        if (_running.value) return
        _running.value = true
        connectJob?.cancel()
        connectJob = scope.launch {
            var backoffMs = 1000L
            while (isActive && _running.value) {
                val cfg = NodeConfig.load(applicationContext)
                if (cfg.hubUrl.isBlank() || cfg.token.isBlank()) {
                    _status.value = "Error: Hub URL or Token empty"
                    appendLog("Missing Hub URL or Token")
                    _running.value = false
                    break
                }

                maintainAccessibilityPolicy()

                val arch = Build.SUPPORTED_ABIS.firstOrNull() ?: "aarch64"
                val url = buildString {
                    append(cfg.hubUrl.trimEnd('/'))
                    append("?node_id=").append(URLEncoder.encode(cfg.nodeId, "UTF-8"))
                    append("&os=android")
                    append("&arch=").append(URLEncoder.encode(arch, "UTF-8"))
                    append("&token=").append(URLEncoder.encode(cfg.token, "UTF-8"))
                }

                val closedSignal = CompletableDeferred<Unit>()
                activeClosedSignal = closedSignal
                _status.value = "Connecting to ${cfg.hubUrl}..."
                appendLog("Connecting as '${cfg.nodeId}' (${cfg.engineMode.name})...")

                val req = Request.Builder().url(url).build()
                val ws = httpClient.newWebSocket(req, object : WebSocketListener() {
                    override fun onOpen(webSocket: WebSocket, response: Response) {
                        backoffMs = 1000L
                        _status.value = "Connected (${cfg.nodeId})"
                        updateNotification("Connected: ${cfg.nodeId}")
                        appendLog("Connected to Hub!")
                    }

                    override fun onMessage(webSocket: WebSocket, text: String) {
                        handleIncomingFrame(webSocket, text)
                    }

                    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                        webSocket.close(1000, null)
                    }

                    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                        appendLog("Disconnected ($code $reason)")
                        closedSignal.complete(Unit)
                    }

                    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                        appendLog("WS error: ${t.message}")
                        closedSignal.complete(Unit)
                    }
                })
                activeWs = ws

                // Periodic ForgeDock Heartbeat + half-open detection + Accessibility policy
                val hbJob = launch {
                    while (isActive && !closedSignal.isCompleted) {
                        delay(20_000)
                        if (closedSignal.isCompleted) break
                        val hb = JSONObject().apply {
                            put("type", "heartbeat")
                            put("node_id", cfg.nodeId)
                            put("ts", System.currentTimeMillis() / 1000L)
                        }
                        val sent = runCatching { ws.send(hb.toString()) }.getOrDefault(false)
                        if (!sent) {
                            appendLog("Heartbeat failed (half-open socket), reconnecting...")
                            ws.cancel()
                            closedSignal.complete(Unit)
                            break
                        }
                        maintainAccessibilityPolicy()
                    }
                }

                closedSignal.await()
                hbJob.cancel()
                activeWs = null
                activeClosedSignal = null

                if (!_running.value) break
                _status.value = "Reconnecting in ${backoffMs / 1000}s..."
                updateNotification("Reconnecting...")
                delay(backoffMs)
                backoffMs = (backoffMs * 2).coerceAtMost(20_000L)
            }
            _status.value = "Disconnected"
        }
    }

    private fun handleIncomingFrame(ws: WebSocket, text: String) {
        val frame = runCatching { JSONObject(text) }.getOrNull() ?: return
        if (frame.optString("type") != "tool_invoke") return

        val reqId = frame.optString("req_id", "")
        val tool = frame.optString("tool", "")
        val args = frame.optJSONObject("args") ?: JSONObject()

        scope.launch {
            val t0 = System.currentTimeMillis()
            appendLog("-> $tool")
            val resp = JSONObject().apply {
                put("type", "tool_result")
                put("req_id", reqId)
            }
            try {
                val out = executor.execute(tool, args)
                resp.put("ok", true)
                resp.put("content", out)
                appendLog("<- $tool OK (${System.currentTimeMillis() - t0}ms)")
            } catch (e: Throwable) {
                resp.put("ok", false)
                resp.put("content", e.message ?: e.javaClass.simpleName)
                appendLog("<- $tool ERR: ${e.message}")
            }
            val ok = runCatching { ws.send(resp.toString()) }.getOrDefault(false)
            if (!ok) {
                appendLog("Send failed for $tool, forcing reconnect...")
                ws.cancel()
                activeClosedSignal?.complete(Unit)
            }
        }
    }

    private fun stopMesh() {
        _running.value = false
        connectJob?.cancel()
        activeWs?.close(1000, "User stopped")
        activeWs = null
        activeClosedSignal?.complete(Unit)
        activeClosedSignal = null
        _status.value = "Disconnected"
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CH_ID, "ForgeDock Mesh Service", NotificationManager.IMPORTANCE_LOW)
            )
        }
    }

    private fun buildNotification(text: String): Notification {
        return NotificationCompat.Builder(this, CH_ID)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentTitle("ForgeDock Android Node")
            .setContentText(text)
            .setOngoing(true)
            .build()
    }

    private fun updateNotification(text: String) {
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification(text))
    }
}
