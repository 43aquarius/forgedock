package com.forgedock.node.local

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.forgedock.node.MainActivity
import com.forgedock.node.NodeConfig
import com.forgedock.node.R
import com.forgedock.node.mesh.MeshClientService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class StandaloneServerService : Service() {

    companion object {
        const val ACTION_START = "com.forgedock.node.STANDALONE_START"
        const val ACTION_STOP = "com.forgedock.node.STANDALONE_STOP"
        private const val NOTIF_CHANNEL_ID = "forgedock_standalone"
        private const val NOTIF_ID = 4302

        private val _running = MutableStateFlow(false)
        val running: StateFlow<Boolean> = _running

        private val _endpoints = MutableStateFlow<List<Pair<String, String>>>(emptyList())
        val endpoints: StateFlow<List<Pair<String, String>>> = _endpoints

        fun start(context: Context) {
            val intent = Intent(context.applicationContext, StandaloneServerService::class.java)
                .setAction(ACTION_START)
            ContextCompat.startForegroundService(context.applicationContext, intent)
        }

        fun stop(context: Context) {
            val intent = Intent(context.applicationContext, StandaloneServerService::class.java)
                .setAction(ACTION_STOP)
            context.applicationContext.startService(intent)
        }
    }

    private var server: LocalMcpServer? = null
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopServerAndTunnels()
            stopSelf()
            return START_NOT_STICKY
        }

        val cfg = NodeConfig.load(applicationContext)
        startForeground(NOTIF_ID, buildNotification(cfg.localMcpPort, cfg.localMcpAllowLan))

        val srv = server ?: LocalMcpServer(applicationContext).also { server = it }
        val ok = srv.start(cfg.localMcpPort, cfg.localMcpAllowLan)
        if (!ok) {
            _running.value = false
            _endpoints.value = emptyList()
            stopSelf()
            return START_NOT_STICKY
        }
        _running.value = true
        _endpoints.value = LocalMcpServer.detectEndpoints(srv.boundPort, srv.allowLan)
        return START_STICKY
    }

    override fun onDestroy() {
        stopServerAndTunnels()
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun stopServerAndTunnels() {
        server?.stop()
        server = null
        _running.value = false
        _endpoints.value = emptyList()
        serviceScope.launch {
            runCatching { AddonManager.stopAllTunnels(applicationContext) }
        }
        MeshClientService.appendLog("Standalone MCP server stopped")
    }

    private fun buildNotification(port: Int, allowLan: Boolean): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            if (nm.getNotificationChannel(NOTIF_CHANNEL_ID) == null) {
                nm.createNotificationChannel(
                    NotificationChannel(
                        NOTIF_CHANNEL_ID,
                        getString(R.string.notif_standalone_channel),
                        NotificationManager.IMPORTANCE_LOW
                    )
                )
            }
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val bindDesc = if (allowLan) "0.0.0.0:$port" else "127.0.0.1:$port"
        return NotificationCompat.Builder(this, NOTIF_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentTitle(getString(R.string.notif_standalone_title))
            .setContentText(getString(R.string.notif_standalone_running, bindDesc))
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
    }
}
