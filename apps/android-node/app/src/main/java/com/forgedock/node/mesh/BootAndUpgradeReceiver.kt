package com.forgedock.node.mesh

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.forgedock.node.NodeConfig

class BootAndUpgradeReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        val action = intent?.action ?: return
        val appCtx = context.applicationContext
        val keep = runCatching { NodeConfig.shouldKeepConnected(appCtx) }.getOrNull() ?: return
        if (!keep) {
            MeshClientService.cancelKeepaliveWatchdog(appCtx)
            return
        }

        val reason = when (action) {
            Intent.ACTION_MY_PACKAGE_REPLACED -> "package_replaced"
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_LOCKED_BOOT_COMPLETED,
            "android.intent.action.QUICKBOOT_POWERON",
            "com.htc.intent.action.QUICKBOOT_POWERON" -> "boot_completed"
            MeshClientService.ACTION_KEEPALIVE_TICK -> "watchdog_tick"
            else -> action
        }

        MeshClientService.appendLog("Auto-revive trigger: $reason")
        val started = MeshClientService.ensureRunning(appCtx, reason)
        if (!started) {
            MeshClientService.scheduleKeepaliveWatchdog(appCtx, 5 * 60_000L)
        }
    }
}
