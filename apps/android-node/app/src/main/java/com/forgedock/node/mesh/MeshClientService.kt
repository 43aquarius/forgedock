package com.forgedock.node.mesh

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Intent
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.forgedock.node.NodeConfig
import com.forgedock.node.exec.AndroidToolExecutor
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

class MeshClientService : Service() {

    companion object {
        const val ACTION_START = "com.forgedock.node.START"
        const val ACTION_STOP = "com.forgedock.node.STOP"
        private const val CH_ID = "forgedock_mesh_channel"
        private const val NOTIF_ID = 1001

        private val _status = MutableStateFlow("Disconnected")
        val status: StateFlow<String> = _status

        private val _running = MutableStateFlow(false)
        val running: StateFlow<Boolean> = _running

        private val _logs = MutableStateFlow("Ready.\n")
        val logs: StateFlow<String> = _logs

        fun appendLog(msg: String) {
            val ts = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
            val next = "[$ts] $msg\n" + _logs.value
            _logs.value = next.take(4000)
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var connectJob: Job? = null
    private var activeWs: WebSocket? = null
    private lateinit var executor: AndroidToolExecutor

    private val httpClient by lazy {
        OkHttpClient.Builder()
            .pingInterval(20, TimeUnit.SECONDS)
            .readTimeout(0, TimeUnit.MILLISECONDS)
            .build()
    }

    override fun onCreate() {
        super.onCreate()
        executor = AndroidToolExecutor(applicationContext)
        createNotificationChannel()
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
        stopMesh()
        scope.cancel()
        super.onDestroy()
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

                val arch = Build.SUPPORTED_ABIS.firstOrNull() ?: "aarch64"
                val url = buildString {
                    append(cfg.hubUrl.trimEnd('/'))
                    append("?node_id=").append(URLEncoder.encode(cfg.nodeId, "UTF-8"))
                    append("&os=android")
                    append("&arch=").append(URLEncoder.encode(arch, "UTF-8"))
                    append("&token=").append(URLEncoder.encode(cfg.token, "UTF-8"))
                }

                val closedSignal = kotlinx.coroutines.CompletableDeferred<Unit>()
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

                // Periodic ForgeDock Heartbeat while connected
                val hbJob = launch {
                    while (isActive && !closedSignal.isCompleted) {
                        delay(25_000)
                        val hb = JSONObject().apply {
                            put("type", "heartbeat")
                            put("node_id", cfg.nodeId)
                            put("ts", System.currentTimeMillis() / 1000L)
                        }
                        ws.send(hb.toString())
                    }
                }

                closedSignal.await()
                hbJob.cancel()
                activeWs = null

                if (!_running.value) break
                _status.value = "Reconnecting in ${backoffMs / 1000}s..."
                updateNotification("Reconnecting...")
                delay(backoffMs)
                backoffMs = (backoffMs * 2).coerceAtMost(30_000L)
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
            ws.send(resp.toString())
        }
    }

    private fun stopMesh() {
        _running.value = false
        connectJob?.cancel()
        activeWs?.close(1000, "User stopped")
        activeWs = null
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
