package com.forgedock.node.shizuku

import android.content.ComponentName
import android.content.Context
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.IBinder
import com.forgedock.node.BuildConfig
import com.forgedock.node.R
import rikka.shizuku.Shizuku

object ShizukuManager {
    const val REQ_CODE_SHIZUKU = 10042

    @Volatile
    private var service: IShizukuControl? = null

    @Volatile
    private var bound = false

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
            service = if (binder != null && binder.pingBinder()) {
                IShizukuControl.Stub.asInterface(binder)
            } else {
                null
            }
            bound = service != null
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            service = null
            bound = false
        }
    }

    fun isShizukuRunning(): Boolean = runCatching { Shizuku.pingBinder() }.getOrDefault(false)

    fun hasPermission(): Boolean {
        if (!isShizukuRunning()) return false
        return runCatching {
            Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
        }.getOrDefault(false)
    }

    fun requestPermission() {
        if (isShizukuRunning() && !hasPermission()) {
            runCatching { Shizuku.requestPermission(REQ_CODE_SHIZUKU) }
        }
    }

    fun ensureBound(context: Context): IShizukuControl? {
        service?.let {
            if (runCatching { it.ping() }.getOrDefault(false)) return it
        }
        if (!hasPermission()) return null

        val args = Shizuku.UserServiceArgs(
            ComponentName(context.packageName, ShizukuUserService::class.java.name)
        )
            .daemon(false)
            .processNameSuffix("forgedock_shizuku")
            .debuggable(BuildConfig.DEBUG)
            .version(BuildConfig.VERSION_CODE)

        runCatching {
            Shizuku.bindUserService(args, connection)
        }
        // Brief spin-wait for Binder attach (usually < 120ms)
        val deadline = System.currentTimeMillis() + 1200L
        while (service == null && System.currentTimeMillis() < deadline) {
            Thread.sleep(40)
        }
        return service
    }

    fun statusSummary(): String = when {
        !isShizukuRunning() -> "Not running (start Shizuku app via Wireless Debugging)"
        !hasPermission() -> "Running (tap Authorize Shizuku)"
        service != null -> "Active & Bound (UID 2000 HW Input Ready)"
        else -> "Authorized (binds on demand)"
    }

    fun statusSummary(context: Context): String = when {
        !isShizukuRunning() -> context.getString(R.string.shizuku_not_running)
        !hasPermission() -> context.getString(R.string.shizuku_need_auth)
        service != null -> context.getString(R.string.shizuku_active_bound)
        else -> context.getString(R.string.shizuku_authorized_ondemand)
    }
}
