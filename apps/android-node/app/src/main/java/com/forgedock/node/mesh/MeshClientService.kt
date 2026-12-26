package com.forgedock.node.mesh

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.PendingIntent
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
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.forgedock.node.EngineMode
import com.forgedock.node.MainActivity
import com.forgedock.node.R
import com.forgedock.node.NodeConfig
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.exec.AndroidToolExecutor
import com.forgedock.node.shizuku.ShizukuManager
import kotlinx.coroutines.CancellationException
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
import kotlinx.coroutines.withTimeoutOrNull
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
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.random.Random

class MeshClientService : Service() {

    sealed class ConnState {
        object Disconnected : ConnState()
        object MissingConfig : ConnState()
        data class Connecting(val hubUrl: String) : ConnState()
        data class Connected(val nodeId: String) : ConnState()
        data class Reconnecting(val waitSec: Long) : ConnState()

        fun toLabel(context: Context): String = when (this) {
            Disconnected -> context.getString(R.string.conn_disconnected)
            MissingConfig -> context.getString(R.string.conn_error_empty)
            is Connecting -> context.getString(R.string.conn_connecting, hubUrl)
            is Connected -> context.getString(R.string.conn_connected, nodeId)
            is Reconnecting -> context.getString(R.string.conn_reconnecting, waitSec)
        }
    }

    companion object {
        const val ACTION_START = "com.forgedock.node.START"
        const val ACTION_STOP = "com.forgedock.node.STOP"
        const val ACTION_ENSURE_CONNECTED = "com.forgedock.node.ENSURE_CONNECTED"
        const val ACTION_KEEPALIVE_TICK = "com.forgedock.node.KEEPALIVE_TICK"
        private const val CH_ID = "forgedock_mesh_channel"
        private const val NOTIF_ID = 1001
        private const val WATCHDOG_REQ_CODE = 4301
        private const val WATCHDOG_INTERVAL_MS = 15 * 60_000L
        private const val INBOUND_ZOMBIE_TIMEOUT_MS = 65_000L
        const val A11Y_COMPONENT =
            "com.forgedock.node/com.forgedock.node.a11y.ForgeDockAccessibilityService"
        private const val ON_DEMAND_IDLE_MS = 60_000L

        private val _status = MutableStateFlow("Disconnected")
        val status: StateFlow<String> = _status

        private val _connState = MutableStateFlow<ConnState>(ConnState.Disconnected)
        val connState: StateFlow<ConnState> = _connState

        private fun setConnState(state: ConnState, rawText: String) {
            _connState.value = state
            _status.value = rawText
        }

        private val _running = MutableStateFlow(false)
        val running: StateFlow<Boolean> = _running

        private val _logs = MutableStateFlow("Ready.\n")
        val logs: StateFlow<String> = _logs

        private const val MANUAL_DISABLE_WINDOW_MS = 15_000L

        private val lastA11yUseMs = AtomicLong(0L)
        private val lastInboundElapsedMs = AtomicLong(0L)
        private val manualA11yDisabled = AtomicBoolean(false)
        private val lastAutoHealElapsedMs = AtomicLong(0L)

        fun markA11yUsed() {
            lastA11yUseMs.set(System.currentTimeMillis())
        }

        fun isA11yManualDisabled(): Boolean = manualA11yDisabled.get()

        fun resetA11yManualDisabled() {
            manualA11yDisabled.set(false)
        }

        fun onA11yConnected() {
            manualA11yDisabled.set(false)
        }

        fun onA11yDisconnected() {
            val healTs = lastAutoHealElapsedMs.get()
            if (healTs > 0L && (SystemClock.elapsedRealtime() - healTs) <= MANUAL_DISABLE_WINDOW_MS) {
                if (manualA11yDisabled.compareAndSet(false, true)) {
                    appendLog("Accessibility disabled within 15s of self-heal -> paused auto-heal (manual override)")
                }
            }
        }

        fun lastInboundAgeMs(): Long {
            val ts = lastInboundElapsedMs.get()
            if (ts <= 0L) return -1L
            return (SystemClock.elapsedRealtime() - ts).coerceAtLeast(0L)
        }

        fun ensureRunning(context: Context, reason: String = "manual"): Boolean {
            val appCtx = context.applicationContext
            val intent = Intent(appCtx, MeshClientService::class.java).apply {
                action = ACTION_ENSURE_CONNECTED
                putExtra("reason", reason)
            }
            return runCatching {
                ContextCompat.startForegroundService(appCtx, intent)
                true
            }.onFailure { e ->
                appendLog("ensureRunning($reason) deferred: ${e.message}")
            }.getOrDefault(false)
        }

        private fun buildWatchdogPendingIntent(context: Context): PendingIntent {
            val intent = Intent(context.applicationContext, BootAndUpgradeReceiver::class.java).apply {
                action = ACTION_KEEPALIVE_TICK
            }
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            return PendingIntent.getBroadcast(context.applicationContext, WATCHDOG_REQ_CODE, intent, flags)
        }

        fun scheduleKeepaliveWatchdog(context: Context, delayMs: Long = WATCHDOG_INTERVAL_MS) {
            val appCtx = context.applicationContext
            if (!NodeConfig.shouldKeepConnected(appCtx)) return
            runCatching {
                val am = appCtx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                val triggerAt = SystemClock.elapsedRealtime() + delayMs.coerceAtLeast(1500L)
                val pi = buildWatchdogPendingIntent(appCtx)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                    am.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, pi)
                } else {
                    am.set(AlarmManager.ELAPSED_REALTIME_WAKEUP, triggerAt, pi)
                }
            }
        }

        fun cancelKeepaliveWatchdog(context: Context) {
            val appCtx = context.applicationContext
            runCatching {
                val am = appCtx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                am.cancel(buildWatchdogPendingIntent(appCtx))
            }
        }

        fun clearLogs() {
            _logs.value = ""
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
    @Volatile
    private var activeBackoffSignal: CompletableDeferred<Unit>? = null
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
        val action = intent?.action
        if (action == ACTION_STOP) {
            NodeConfig.setKeepConnected(applicationContext, false)
            cancelKeepaliveWatchdog(applicationContext)
            stopMesh()
            stopSelf()
            return START_NOT_STICKY
        }

        if (action == ACTION_START) {
            NodeConfig.setKeepConnected(applicationContext, true)
            resetA11yManualDisabled()
        }

        startForeground(
            NOTIF_ID,
            buildNotification(
                if (_connState.value is ConnState.Disconnected) getString(R.string.notif_connecting)
                else _connState.value.toLabel(this)
            )
        )

        if (action != ACTION_START && !NodeConfig.shouldKeepConnected(applicationContext)) {
            appendLog("Keep-connected disabled; stopping idle service")
            cancelKeepaliveWatchdog(applicationContext)
            stopMesh()
            stopSelf()
            return START_NOT_STICKY
        }

        val reason = intent?.getStringExtra("reason") ?: (action ?: "sticky_restart")
        if (action == null) {
            appendLog("Service restarted by OS (START_STICKY)")
        } else if (action == ACTION_ENSURE_CONNECTED) {
            appendLog("Keepalive ensure ($reason)")
        }

        scheduleKeepaliveWatchdog(applicationContext, WATCHDOG_INTERVAL_MS)
        startMeshLoop(forceProbe = (action == ACTION_ENSURE_CONNECTED || action == ACTION_KEEPALIVE_TICK))
        return START_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (NodeConfig.shouldKeepConnected(applicationContext)) {
            appendLog("Task removed; scheduling 2s keepalive self-heal")
            scheduleKeepaliveWatchdog(applicationContext, 2_000L)
        }
        super.onTaskRemoved(rootIntent)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        val shouldRevive = NodeConfig.shouldKeepConnected(applicationContext)
        executor.releaseVirtualDisplay()
        unregisterNetworkMonitor()
        stopMesh()
        scope.cancel()
        if (shouldRevive) {
            appendLog("Service destroyed unexpectedly; scheduling 5s revive")
            scheduleKeepaliveWatchdog(applicationContext, 5_000L)
        }
        super.onDestroy()
    }

    private fun wakeBackoff() {
        activeBackoffSignal?.complete(Unit)
    }

    private fun probeOrResetStaleSocket(reason: String, staleThresholdMs: Long) {
        val ws = activeWs
        if (ws == null) {
            wakeBackoff()
            return
        }
        val idleMs = lastInboundAgeMs()
        if (idleMs > staleThresholdMs) {
            appendLog("$reason: inbound silent ${idleMs / 1000}s, resetting socket...")
            ws.cancel()
            activeClosedSignal?.complete(Unit)
            wakeBackoff()
        }
    }

    private fun acquireShortWakeLock(tag: String, timeoutMs: Long): PowerManager.WakeLock? {
        return runCatching {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ForgeDock:$tag").apply {
                setReferenceCounted(false)
                acquire(timeoutMs)
            }
        }.getOrNull()
    }

    private fun registerNetworkMonitor() {
        runCatching {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val req = NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .build()
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    if (_running.value) {
                        if (activeWs == null) {
                            appendLog("Network available, reconnecting immediately...")
                            wakeBackoff()
                        } else {
                            probeOrResetStaleSocket("Network changed", 25_000L)
                        }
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
            if (manualA11yDisabled.get()) return
            lastAutoHealElapsedMs.set(SystemClock.elapsedRealtime())
            if (setAccessibilityEnabled(applicationContext, true)) {
                appendLog("Self-healed Accessibility Service")
            }
        }
    }

    private fun startMeshLoop(forceProbe: Boolean = false) {
        if (_running.value && connectJob?.isActive == true) {
            if (forceProbe) {
                probeOrResetStaleSocket("Watchdog probe", 45_000L)
            }
            return
        }
        _running.value = true
        connectJob?.cancel()
        connectJob = scope.launch {
            var backoffMs = 1_000L
            while (isActive && _running.value) {
                try {
                    val cfg = NodeConfig.load(applicationContext)
                    if (cfg.hubUrl.isBlank() || cfg.token.isBlank()) {
                        setConnState(ConnState.MissingConfig, "Error: Hub URL or Token empty")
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
                    setConnState(ConnState.Connecting(cfg.hubUrl), "Connecting to ${cfg.hubUrl}...")
                    appendLog("Connecting as '${cfg.nodeId}' (${cfg.engineMode.name})...")

                    val req = Request.Builder().url(url).build()
                    val ws = httpClient.newWebSocket(req, object : WebSocketListener() {
                        override fun onOpen(webSocket: WebSocket, response: Response) {
                            backoffMs = 1_000L
                            lastInboundElapsedMs.set(SystemClock.elapsedRealtime())
                            setConnState(ConnState.Connected(cfg.nodeId), "Connected (${cfg.nodeId})")
                            updateNotification(getString(R.string.notif_connected, cfg.nodeId))
                            appendLog("Connected to Hub!")
                        }

                        override fun onMessage(webSocket: WebSocket, text: String) {
                            lastInboundElapsedMs.set(SystemClock.elapsedRealtime())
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

                    // Periodic ForgeDock Heartbeat + inbound zombie detection + Accessibility policy + watchdog refresh
                    val hbJob = launch {
                        var tickCount = 0
                        while (isActive && !closedSignal.isCompleted) {
                            delay(20_000L)
                            if (closedSignal.isCompleted) break
                            tickCount++

                            val idleInbound = lastInboundAgeMs()
                            if (idleInbound > INBOUND_ZOMBIE_TIMEOUT_MS) {
                                appendLog("No Hub heartbeat for ${idleInbound / 1000}s (zombie socket), reconnecting...")
                                ws.cancel()
                                closedSignal.complete(Unit)
                                break
                            }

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
                            if (tickCount % 30 == 0) {
                                scheduleKeepaliveWatchdog(applicationContext, WATCHDOG_INTERVAL_MS)
                            }
                        }
                    }

                    closedSignal.await()
                    hbJob.cancel()
                    activeWs = null
                    activeClosedSignal = null
                } catch (ce: CancellationException) {
                    throw ce
                } catch (t: Throwable) {
                    appendLog("Mesh loop error: ${t.message ?: t.javaClass.simpleName}")
                    activeWs?.cancel()
                    activeWs = null
                    activeClosedSignal = null
                }

                if (!_running.value) break
                val waitMs = backoffMs + Random.nextLong(0L, 600L)
                val waitSec = waitMs / 1000L
                setConnState(ConnState.Reconnecting(waitSec), "Reconnecting in ${waitSec}s...")
                updateNotification(getString(R.string.notif_reconnecting))
                val retrySignal = CompletableDeferred<Unit>()
                activeBackoffSignal = retrySignal
                withTimeoutOrNull(waitMs) { retrySignal.await() }
                activeBackoffSignal = null
                backoffMs = (backoffMs * 2L).coerceAtMost(30_000L)
            }
            setConnState(ConnState.Disconnected, "Disconnected")
        }
    }

    private fun handleIncomingFrame(ws: WebSocket, text: String) {
        val frame = runCatching { JSONObject(text) }.getOrNull() ?: return
        val frameType = frame.optString("type")
        if (frameType == "heartbeat") return
        if (frameType != "tool_invoke") return

        val reqId = frame.optString("req_id", "")
        val tool = frame.optString("tool", "")
        val args = frame.optJSONObject("args") ?: JSONObject()

        scope.launch {
            val wl = acquireShortWakeLock("ToolExec", 70_000L)
            try {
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
            } finally {
                runCatching { if (wl?.isHeld == true) wl.release() }
            }
        }
    }

    private fun stopMesh() {
        _running.value = false
        activeBackoffSignal?.complete(Unit)
        activeBackoffSignal = null
        connectJob?.cancel()
        connectJob = null
        activeWs?.close(1000, "User stopped")
        activeWs = null
        activeClosedSignal?.complete(Unit)
        activeClosedSignal = null
        lastInboundElapsedMs.set(0L)
        setConnState(ConnState.Disconnected, "Disconnected")
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CH_ID, getString(R.string.notif_channel_name), NotificationManager.IMPORTANCE_LOW)
            )
        }
    }

    private fun buildNotification(text: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CH_ID)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentTitle(getString(R.string.notif_title))
            .setContentText(text)
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
    }

    private fun updateNotification(text: String) {
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification(text))
    }
}
