package com.forgedock.node.exec

import android.accessibilityservice.AccessibilityService
import android.app.ActivityManager
import android.app.KeyguardManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.os.SystemClock
import android.util.Base64
import android.util.DisplayMetrics
import android.view.KeyEvent
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import com.forgedock.node.BuildConfig
import com.forgedock.node.EngineMode
import com.forgedock.node.NodeConfig
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.a11y.compressBitmapToJpeg
import com.forgedock.node.mesh.MeshClientService
import com.forgedock.node.shizuku.IShizukuControl
import com.forgedock.node.shizuku.ShizukuManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

class AndroidToolExecutor(private val context: Context) {

    companion object {
        private val unlockFailedLockout = AtomicBoolean(false)
        private const val VIRTUAL_DISPLAY_FLAG_SUPPORTS_TOUCH = 1 shl 6
        private const val VIRTUAL_DISPLAY_FLAG_TRUSTED = 1 shl 10

        fun resetUnlockLockout() {
            unlockFailedLockout.set(false)
        }
    }

    @Volatile
    private var virtualDisplay: VirtualDisplay? = null
    @Volatile
    private var virtualReader: ImageReader? = null
    @Volatile
    private var virtualDisplayId: Int = -1
    @Volatile
    private var virtualDisplayWidth: Int = 0
    @Volatile
    private var virtualDisplayHeight: Int = 0
    @Volatile
    private var virtualDisplayFlagsUsed: Int = 0
    @Volatile
    private var lastVirtualJpeg: Triple<ByteArray, Int, Int>? = null
    private val mutedVirtualPackages = Collections.synchronizedSet(LinkedHashSet<String>())

    private fun screenSize(): Pair<Int, Int> {
        val wm = context.getSystemService(Context.WINDOW_SERVICE) as WindowManager
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val b = wm.currentWindowMetrics.bounds
            Pair(b.width(), b.height())
        } else {
            @Suppress("DEPRECATION")
            val dm = DisplayMetrics().also { wm.defaultDisplay.getRealMetrics(it) }
            Pair(dm.widthPixels, dm.heightPixels)
        }
    }

    private fun screenDpi(): Int {
        return context.resources.displayMetrics.densityDpi.coerceIn(160, 640)
    }

    private fun mode(): EngineMode = NodeConfig.load(context).engineMode

    private fun shizuku(): IShizukuControl? {
        if (mode() == EngineMode.ACCESSIBILITY_ONLY) return null
        return ShizukuManager.ensureBound(context)
    }

    private fun a11y(enableOnDemand: Boolean = false): ForgeDockAccessibilityService? {
        val cfg = NodeConfig.load(context)
        if (cfg.engineMode == EngineMode.SHIZUKU_ONLY) return null
        ForgeDockAccessibilityService.instance?.let {
            MeshClientService.markA11yUsed()
            return it
        }
        if (enableOnDemand && cfg.onDemandA11y && !MeshClientService.isA11yManualDisabled()) {
            if (MeshClientService.setAccessibilityEnabled(context, true)) {
                MeshClientService.appendLog("On-demand Accessibility -> ON")
                val deadline = SystemClock.uptimeMillis() + 1600L
                while (SystemClock.uptimeMillis() < deadline) {
                    ForgeDockAccessibilityService.instance?.let { svc ->
                        MeshClientService.markA11yUsed()
                        return svc
                    }
                    Thread.sleep(100)
                }
            }
        }
        return ForgeDockAccessibilityService.instance
    }

    private fun screenSizeForDisplay(displayId: Int): Pair<Int, Int> {
        if (displayId <= 0) return screenSize()
        if (displayId == virtualDisplayId && virtualDisplayWidth > 0 && virtualDisplayHeight > 0) {
            return Pair(virtualDisplayWidth, virtualDisplayHeight)
        }
        val dm = context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
        val disp = dm.getDisplay(displayId)
        if (disp != null) {
            val mode = disp.mode
            if (mode != null && mode.physicalWidth > 0 && mode.physicalHeight > 0) {
                return Pair(mode.physicalWidth, mode.physicalHeight)
            }
            @Suppress("DEPRECATION")
            val metrics = DisplayMetrics().also { disp.getRealMetrics(it) }
            if (metrics.widthPixels > 0 && metrics.heightPixels > 0) {
                return Pair(metrics.widthPixels, metrics.heightPixels)
            }
        }
        return screenSize()
    }

    private fun toPixel(normX: Double, normY: Double, displayId: Int = 0): Pair<Float, Float> {
        val (w, h) = screenSizeForDisplay(displayId)
        val px = ((normX.coerceIn(0.0, 1000.0) / 1000.0) * w).toFloat()
        val py = ((normY.coerceIn(0.0, 1000.0) / 1000.0) * h).toFloat()
        return Pair(px, py)
    }

    @Synchronized
    private fun ensureVirtualDisplay(shortEdgeTarget: Int = 720): Int {
        if (virtualDisplay != null && virtualDisplayId > 0) {
            return virtualDisplayId
        }
        val (physW, physH) = screenSize()
        val physDpi = screenDpi()
        val shortEdge = minOf(physW, physH)
        val (vw, vh, vdpi) = if (shortEdge > shortEdgeTarget && shortEdgeTarget >= 360) {
            val scale = shortEdgeTarget.toFloat() / shortEdge.toFloat()
            val nw = ((physW * scale).toInt().coerceAtLeast(360) and 0x7FFFFFFE)
            val nh = ((physH * scale).toInt().coerceAtLeast(360) and 0x7FFFFFFE)
            val ndpi = (physDpi * scale).toInt().coerceIn(160, 480)
            Triple(nw, nh, ndpi)
        } else {
            Triple(physW, physH, physDpi)
        }

        val dm = context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
        val reader = ImageReader.newInstance(vw, vh, PixelFormat.RGBA_8888, 2)
        val baseFlags = DisplayManager.VIRTUAL_DISPLAY_FLAG_PUBLIC or
            DisplayManager.VIRTUAL_DISPLAY_FLAG_OWN_CONTENT_ONLY
        val candidateFlags = intArrayOf(
            baseFlags or VIRTUAL_DISPLAY_FLAG_SUPPORTS_TOUCH or VIRTUAL_DISPLAY_FLAG_TRUSTED,
            baseFlags or VIRTUAL_DISPLAY_FLAG_SUPPORTS_TOUCH,
            baseFlags
        )

        var created: VirtualDisplay? = null
        var usedFlags = 0
        var lastError: Throwable? = null
        for (flags in candidateFlags) {
            val attempt = runCatching {
                dm.createVirtualDisplay("ForgeDockVirtual", vw, vh, vdpi, reader.surface, flags)
            }
            val vd = attempt.getOrNull()
            if (vd != null) {
                created = vd
                usedFlags = flags
                break
            }
            lastError = attempt.exceptionOrNull()
        }

        if (created == null) {
            runCatching { reader.close() }
            throw IllegalStateException("Failed to create VirtualDisplay: ${lastError?.message ?: "null"}")
        }

        virtualReader = reader
        virtualDisplay = created
        virtualDisplayId = created.display.displayId
        virtualDisplayWidth = vw
        virtualDisplayHeight = vh
        virtualDisplayFlagsUsed = usedFlags
        lastVirtualJpeg = null
        MeshClientService.appendLog(
            "Created VirtualDisplay #$virtualDisplayId (${vw}x${vh} @${vdpi}dpi, flags=0x${usedFlags.toString(16)})"
        )
        return virtualDisplayId
    }

    @Synchronized
    private fun captureVirtualDisplayJpeg(maxEdge: Int, quality: Int): Triple<ByteArray, Int, Int>? {
        val reader = virtualReader ?: return null
        val image = runCatching { reader.acquireLatestImage() }.getOrNull()
            ?: return lastVirtualJpeg
        val result = try {
            val plane = image.planes.firstOrNull() ?: return lastVirtualJpeg
            val buffer = plane.buffer
            val pixelStride = plane.pixelStride
            val rowStride = plane.rowStride
            val rowPadding = rowStride - pixelStride * image.width
            val paddedW = image.width + (if (pixelStride > 0 && rowPadding > 0) rowPadding / pixelStride else 0)
            val fullBmp = Bitmap.createBitmap(paddedW, image.height, Bitmap.Config.ARGB_8888)
            fullBmp.copyPixelsFromBuffer(buffer)
            val cropped = if (paddedW != image.width) {
                val c = Bitmap.createBitmap(fullBmp, 0, 0, image.width, image.height)
                fullBmp.recycle()
                c
            } else {
                fullBmp
            }
            try {
                compressBitmapToJpeg(cropped, maxEdge, quality)
            } finally {
                cropped.recycle()
            }
        } catch (_: Throwable) {
            lastVirtualJpeg
        } finally {
            runCatching { image.close() }
        }
        if (result != null) {
            lastVirtualJpeg = result
        }
        return result
    }

    private fun muteVirtualPackage(sz: IShizukuControl, pkg: String): Boolean {
        val safePkg = pkg.replace(Regex("[^a-zA-Z0-9._]"), "")
        if (safePkg.isEmpty()) return false
        val out = runCatching {
            sz.execShell("appops set $safePkg PLAY_AUDIO ignore </dev/null >/dev/null 2>&1", 4)
        }.getOrDefault("")
        val ok = out.startsWith("EXIT_CODE:0")
        if (ok) mutedVirtualPackages.add(safePkg)
        return ok
    }

    private fun restoreMutedVirtualPackages(onlyPkg: String? = null): Int {
        val sz = shizuku() ?: return 0
        val safeOnly = onlyPkg?.replace(Regex("[^a-zA-Z0-9._]"), "")?.ifEmpty { null }
        val targets = synchronized(mutedVirtualPackages) {
            if (onlyPkg != null) {
                if (safeOnly != null && safeOnly in mutedVirtualPackages) listOf(safeOnly) else emptyList()
            } else {
                mutedVirtualPackages.toList()
            }
        }
        if (targets.isEmpty()) return 0
        var restored = 0
        for (pkg in targets) {
            val out = runCatching {
                sz.execShell("appops set $pkg PLAY_AUDIO allow </dev/null >/dev/null 2>&1", 4)
            }.getOrDefault("")
            if (out.startsWith("EXIT_CODE:0")) {
                mutedVirtualPackages.remove(pkg)
                restored++
            }
        }
        if (restored > 0) {
            MeshClientService.appendLog("Restored PLAY_AUDIO for $restored virtual-display package(s)")
        }
        return restored
    }

    @Synchronized
    fun releaseVirtualDisplay(): Boolean {
        val had = virtualDisplay != null
        restoreMutedVirtualPackages()
        runCatching { virtualDisplay?.release() }
        runCatching { virtualReader?.close() }
        virtualDisplay = null
        virtualReader = null
        virtualDisplayId = -1
        virtualDisplayWidth = 0
        virtualDisplayHeight = 0
        virtualDisplayFlagsUsed = 0
        lastVirtualJpeg = null
        if (had) MeshClientService.appendLog("Released VirtualDisplay")
        return had
    }

    private fun resolveDisplayId(args: JSONObject): Int {
        if (args.optBoolean("virtual_display", false)) {
            return ensureVirtualDisplay()
        }
        val screen = args.optInt("screen", 0)
        return when {
            screen <= 0 -> 0
            screen == 1 -> ensureVirtualDisplay()
            else -> screen
        }
    }

    private fun ensureScreenReady(displayId: Int, allowUnlock: Boolean = true): Boolean {
        if (displayId > 0) return true
        val pm = context.getSystemService(Context.POWER_SERVICE) as PowerManager
        val km = context.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager

        if (!km.isKeyguardLocked) {
            unlockFailedLockout.set(false)
        }

        val sz = shizuku() ?: return pm.isInteractive && !km.isKeyguardLocked

        if (!pm.isInteractive) {
            sz.injectKeyEvent(KeyEvent.KEYCODE_WAKEUP)
            Thread.sleep(380)
        }

        if (allowUnlock && km.isKeyguardLocked) {
            val cfg = NodeConfig.load(context)
            if (cfg.autoUnlock && !unlockFailedLockout.get()) {
                val pin = NodeConfig.loadUnlockPin(context)
                if (!pin.isNullOrEmpty()) {
                    val (sx1, sy1) = toPixel(500.0, 820.0)
                    val (sx2, sy2) = toPixel(500.0, 260.0)
                    sz.injectSwipeHuman(sx1, sy1, sx2, sy2, 260, 0, 0)
                    Thread.sleep(450)
                    sz.unlockWithPin(pin)
                    // Poll up to 1200ms to accommodate slower OEM unlock animations (e.g. MIUI 14)
                    for (step in 0 until 12) {
                        Thread.sleep(100)
                        if (!km.isKeyguardLocked) break
                    }
                    if (km.isKeyguardLocked) {
                        unlockFailedLockout.set(true)
                        MeshClientService.appendLog("Auto-unlock failed; paused to prevent PIN lockout")
                        return false
                    }
                    MeshClientService.appendLog("Auto-unlocked screen")
                }
            }
        }
        return !km.isKeyguardLocked
    }

    fun execute(tool: String, args: JSONObject): String {
        return when (tool) {
            "ops_sys_info" -> execSysInfo()
            "desktop_screenshot", "pc_screenshot" -> execScreenshot(args).toString()
            "desktop_snapshot" -> execSnapshot(args)
            "desktop_find" -> execFind(args)
            "desktop_wait_for" -> execWaitFor(args)
            "desktop_focus_window" -> execFocusWindow(args)
            "desktop_click_at" -> execClickAt(args)
            "desktop_click" -> execClickRef(args)
            "desktop_scroll_at" -> execScrollAt(args)
            "desktop_drag" -> execDrag(args)
            "desktop_type", "desktop_input_paste" -> execInputText(args)
            "desktop_press" -> execPress(args)
            "desktop_batch" -> execBatch(args)
            "desktop_list_apps" -> execListApps(args)
            "desktop_close_app" -> execCloseApp(args)
            "pc_open" -> execOpen(args)
            "pc_notify" -> execNotify(args)
            "pc_clipboard" -> execClipboard(args)
            "shell_exec" -> execShell(args)
            else -> throw IllegalArgumentException("Unsupported tool on Android node: $tool")
        }
    }

    private fun thermalStatusName(status: Int): String {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return "UNSUPPORTED"
        return when (status) {
            PowerManager.THERMAL_STATUS_NONE -> "NONE"
            PowerManager.THERMAL_STATUS_LIGHT -> "LIGHT"
            PowerManager.THERMAL_STATUS_MODERATE -> "MODERATE"
            PowerManager.THERMAL_STATUS_SEVERE -> "SEVERE"
            PowerManager.THERMAL_STATUS_CRITICAL -> "CRITICAL"
            PowerManager.THERMAL_STATUS_EMERGENCY -> "EMERGENCY"
            PowerManager.THERMAL_STATUS_SHUTDOWN -> "SHUTDOWN"
            else -> "UNKNOWN($status)"
        }
    }

    private fun currentThermalInfo(): Pair<Int, String> {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return Pair(-1, "UNSUPPORTED")
        val pm = context.getSystemService(Context.POWER_SERVICE) as PowerManager
        val code = runCatching { pm.currentThermalStatus }.getOrDefault(-1)
        return Pair(code, thermalStatusName(code))
    }

    private fun readBatteryTempC(battIntent: Intent?): Double? {
        val raw = battIntent?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Int.MIN_VALUE) ?: Int.MIN_VALUE
        if (raw == Int.MIN_VALUE || raw <= -500 || raw >= 2000) return null
        return Math.round(raw.toDouble()) / 10.0
    }

    private fun execSysInfo(): String {
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val mi = ActivityManager.MemoryInfo().also { am.getMemoryInfo(it) }
        val totalMb = mi.totalMem / (1024 * 1024)
        val availMb = mi.availMem / (1024 * 1024)
        val usedMb = (totalMb - availMb).coerceAtLeast(0)
        val stat = StatFs(context.filesDir.path)
        val totalGb = stat.totalBytes / (1024.0 * 1024.0 * 1024.0)
        val availGb = stat.availableBytes / (1024.0 * 1024.0 * 1024.0)
        val (w, h) = screenSize()
        val pm = context.getSystemService(Context.POWER_SERVICE) as PowerManager
        val km = context.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        val cfg = NodeConfig.load(context)

        val battIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = battIntent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = battIntent?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
        val batteryPct = if (level >= 0 && scale > 0) (level * 100 / scale) else -1
        val batteryTempC = readBatteryTempC(battIntent)
        val (thermalCode, thermalName) = currentThermalInfo()

        return JSONObject().apply {
            put("hostname", "${Build.MANUFACTURER} ${Build.MODEL}")
            put("os_name", "Android")
            put("os_version", "${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
            put("app_version", BuildConfig.VERSION_NAME)
            put("arch", Build.SUPPORTED_ABIS.firstOrNull() ?: "arm64-v8a")
            put("uptime_sec", SystemClock.elapsedRealtime() / 1000L)
            put("screen", "${w}x${h}")
            put("screen_interactive", pm.isInteractive)
            put("screen_locked", km.isKeyguardLocked)
            put("battery_pct", batteryPct)
            if (batteryTempC != null) put("battery_temp_c", batteryTempC)
            put("thermal_status", thermalName)
            put("thermal_status_code", thermalCode)
            put("engine_mode", cfg.engineMode.name)
            put("shizuku_ready", shizuku() != null)
            put("accessibility_ready", ForgeDockAccessibilityService.instance != null)
            put("a11y_manual_disabled", MeshClientService.isA11yManualDisabled())
            put("on_demand_a11y", cfg.onDemandA11y)
            put("auto_unlock_ready", cfg.autoUnlock && cfg.hasUnlockPin && !unlockFailedLockout.get())
            put("keep_connected", NodeConfig.shouldKeepConnected(context))
            put("last_inbound_age_ms", MeshClientService.lastInboundAgeMs())
            put("virtual_display_id", virtualDisplayId)
            if (virtualDisplayId > 0) {
                put("virtual_display_size", "${virtualDisplayWidth}x${virtualDisplayHeight}")
                put("virtual_display_flags", "0x${virtualDisplayFlagsUsed.toString(16)}")
            }
            put("virtual_display_muted_packages", JSONArray().apply {
                synchronized(mutedVirtualPackages) { mutedVirtualPackages.forEach { put(it) } }
            })
            put("cpu", JSONObject().apply {
                put("cores", Runtime.getRuntime().availableProcessors())
                put("global_usage_pct", 0.0)
                put("load_avg", JSONArray().put(0).put(0).put(0))
            })
            put("memory", JSONObject().apply {
                put("total_mb", totalMb)
                put("used_mb", usedMb)
                put("available_mb", availMb)
                put("usage_pct", if (totalMb > 0) (usedMb * 100.0 / totalMb) else 0.0)
                put("swap_total_mb", 0)
                put("swap_used_mb", 0)
            })
            put("disks", JSONArray().put(JSONObject().apply {
                put("name", "internal")
                put("mount_point", "/data")
                put("fs", "f2fs/ext4")
                put("total_gb", Math.round(totalGb * 10.0) / 10.0)
                put("available_gb", Math.round(availGb * 10.0) / 10.0)
                put("usage_pct", if (totalGb > 0) Math.round(((totalGb - availGb) / totalGb) * 1000.0) / 10.0 else 0.0)
            }))
            put("top_processes", JSONArray())
        }.toString()
    }

    private fun saveScreenshotIfRequested(jpegBytes: ByteArray, outputPath: String, out: JSONObject) {
        if (outputPath.isEmpty()) return
        val target = File(outputPath)
        val directOk = runCatching {
            target.parentFile?.mkdirs()
            target.writeBytes(jpegBytes)
            true
        }.getOrDefault(false)
        if (directOk) {
            out.put("saved_path", target.absolutePath)
            return
        }
        val tmpDir = context.externalCacheDir ?: context.cacheDir
        val tmp = File(tmpDir, "fd_shot_${System.currentTimeMillis()}.jpg")
        runCatching {
            tmp.writeBytes(jpegBytes)
            val qTmp = "'" + tmp.absolutePath.replace("'", "'\\''") + "'"
            val qDst = "'" + outputPath.replace("'", "'\\''") + "'"
            val parentDir = target.parent
            val mkdirCmd = if (!parentDir.isNullOrEmpty()) {
                "mkdir -p '" + parentDir.replace("'", "'\\''") + "' && "
            } else ""
            val sz = shizuku() ?: throw IllegalStateException("Shizuku unavailable for output_path fallback")
            sz.execShell("${mkdirCmd}cp $qTmp $qDst && chmod 644 $qDst", 5)
            out.put("saved_path", outputPath)
        }.onFailure { e ->
            out.put("save_error", e.message ?: "write failed")
        }
        runCatching { tmp.delete() }
    }

    private fun execScreenshot(args: JSONObject): JSONObject {
        val reqMaxEdge = args.optInt("max_edge", 1280).coerceIn(240, 4096)
        val reqQuality = args.optInt("jpeg_quality", 72).coerceIn(20, 95)
        val hasCrop = args.optJSONArray("crop")?.length() == 4
        // Keep sharper source pixels when the Hub will crop a sub-region (e.g. CAPTCHA close-up).
        val maxEdge = if (hasCrop) maxOf(reqMaxEdge, 1280) else reqMaxEdge
        val quality = if (hasCrop) maxOf(reqQuality, 80) else reqQuality
        val outputPath = args.optString("output_path", "").trim()
        val displayId = resolveDisplayId(args)
        ensureScreenReady(displayId, allowUnlock = true)

        // 1. Prefer Shizuku in-process JPEG screencap (stealth + supports displayId + <1MB Binder)
        shizuku()?.let { sz ->
            val jpegBytes = runCatching { sz.takeScreenshotJpegDisplay(maxEdge, quality, displayId) }.getOrNull()
            if (jpegBytes != null && jpegBytes.isNotEmpty()) {
                val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(jpegBytes, 0, jpegBytes.size, opts)
                val w = opts.outWidth.coerceAtLeast(1)
                val h = opts.outHeight.coerceAtLeast(1)
                return JSONObject().apply {
                    put("status", "ok")
                    put("engine", "shizuku")
                    put("display_id", displayId)
                    put("coord_space", "0..1000")
                    put("width", w)
                    put("height", h)
                    put("base64", Base64.encodeToString(jpegBytes, Base64.NO_WRAP))
                    saveScreenshotIfRequested(jpegBytes, outputPath, this)
                }
            }
        }

        // 2. VirtualDisplay ImageReader fallback when `screencap -d <id>` is blocked or empty
        if (displayId > 0 && displayId == virtualDisplayId) {
            captureVirtualDisplayJpeg(maxEdge, quality)?.let { (jpeg, w, h) ->
                return JSONObject().apply {
                    put("status", "ok")
                    put("engine", "virtual_image_reader")
                    put("display_id", displayId)
                    put("coord_space", "0..1000")
                    put("width", w)
                    put("height", h)
                    put("base64", Base64.encodeToString(jpeg, Base64.NO_WRAP))
                    saveScreenshotIfRequested(jpeg, outputPath, this)
                }
            }
        }

        // 3. Fallback to Android 11+ AccessibilityService.takeScreenshot (main display only)
        if (displayId <= 0) {
            a11y(enableOnDemand = true)?.takeScreenshotJpeg(maxEdge, quality)?.let { (jpeg, w, h) ->
                return JSONObject().apply {
                    put("status", "ok")
                    put("engine", "accessibility")
                    put("display_id", 0)
                    put("coord_space", "0..1000")
                    put("width", w)
                    put("height", h)
                    put("base64", Base64.encodeToString(jpeg, Base64.NO_WRAP))
                    saveScreenshotIfRequested(jpeg, outputPath, this)
                }
            }
        }

        throw IllegalStateException(
            if (displayId > 0) "Screenshot unavailable for virtual display #$displayId (no rendered frame yet and screencap returned empty)"
            else "Screenshot unavailable: authorize Shizuku (recommended) or enable Accessibility Service (Android 11+)"
        )
    }

    private fun maybeAttachPostScreenshot(
        result: JSONObject,
        args: JSONObject,
        defaultWaitMs: Int,
        overrideDisplayId: Int? = null
    ): String {
        val wantShot = args.optBoolean("return_screenshot", false)
        val wantSnap = args.optBoolean("return_snapshot", false)
        if (wantShot || wantSnap) {
            val obsArgs = if (
                overrideDisplayId != null &&
                overrideDisplayId > 0 &&
                !args.has("screen") &&
                !args.optBoolean("virtual_display", false)
            ) {
                JSONObject(args.toString()).apply { put("screen", overrideDisplayId) }
            } else {
                args
            }
            val waitMs = obsArgs.optInt("post_action_wait_ms", defaultWaitMs).coerceIn(0, 5000)
            if (waitMs > 0) Thread.sleep(waitMs.toLong())
            if (wantShot) {
                runCatching { execScreenshot(obsArgs) }.onSuccess { shot ->
                    result.put("post_action_screenshot", shot)
                }
            }
            if (wantSnap) {
                runCatching { JSONObject(execSnapshot(obsArgs)) }.onSuccess { snap ->
                    result.put("post_action_snapshot", snap)
                }
            }
        }
        return result.toString()
    }

    private fun execSnapshot(args: JSONObject): String {
        val displayId = resolveDisplayId(args)
        val maxDepth = args.optInt("max_depth", 10).coerceIn(1, 25)
        val interactiveOnly = args.optBoolean("interactive_only", true)
        val compact = args.optBoolean("compact", true)
        val rootRef = args.optString("root_ref", "").ifBlank { null }
        val previousFrame = args.optString("previous_frame", "").ifBlank { null }
        val visibleOnly = args.optBoolean("visible_only", true)

        a11y(enableOnDemand = true)?.let { svc ->
            val effDisplayId = rootRef?.let { svc.getCachedRef(it)?.displayId } ?: displayId
            ensureScreenReady(effDisplayId, allowUnlock = true)
            val (effW, effH) = screenSizeForDisplay(effDisplayId)
            return svc.captureSnapshot(
                effW, effH, maxDepth, interactiveOnly, compact, rootRef, previousFrame, visibleOnly, effDisplayId
            ).toString()
        }

        // Shizuku Stealth fallback: uiautomator dump XML only supports display 0
        if (displayId > 0) {
            throw IllegalStateException("Virtual display #$displayId snapshot requires Accessibility Service (Android 11+)")
        }
        ensureScreenReady(0, allowUnlock = true)
        shizuku()?.let { sz ->
            val xml = sz.dumpUiXml()
            return JSONObject().apply {
                put("engine", "shizuku_uiautomator")
                put("display_id", 0)
                put("tree_status", if (xml.contains("<node")) "rich" else "empty")
                put("coord_space", "0..1000")
                put("xml", xml.take(24000))
            }.toString()
        }

        throw IllegalStateException("Neither Accessibility Service nor Shizuku is active")
    }

    private fun execFind(args: JSONObject): String {
        val displayId = resolveDisplayId(args)
        val svc = a11y(enableOnDemand = true)
            ?: throw IllegalStateException("desktop_find requires Accessibility Service")
        val text = args.optString("text", "").ifBlank { null }
        val name = args.optString("name", "").ifBlank { null }
        val description = args.optString("description", "").ifBlank { null }
        val role = args.optString("role", "").ifBlank { null }
        val nativeId = args.optString("native_id", "").ifBlank { null }
        val exact = args.optBoolean("exact", false)
        val rootRef = args.optString("root_ref", "").ifBlank { null }
        val limit = args.optInt("limit", 20).coerceIn(1, 100)
        val first = args.optBoolean("first", false)
        val countOnly = args.optBoolean("count", false)
        val visibleOnly = args.optBoolean("visible_only", true)
        val includeContext = args.optBoolean("include_context", true)
        val nearText = args.optString("near_text", "").ifBlank { null }
        val effDisplayId = rootRef?.let { svc.getCachedRef(it)?.displayId } ?: displayId
        ensureScreenReady(effDisplayId, allowUnlock = true)
        val (effW, effH) = screenSizeForDisplay(effDisplayId)
        return svc.findElements(
            screenW = effW,
            screenH = effH,
            text = text,
            name = name,
            description = description,
            role = role,
            nativeId = nativeId,
            exact = exact,
            rootRef = rootRef,
            limit = limit,
            first = first,
            countOnly = countOnly,
            visibleOnly = visibleOnly,
            includeContext = includeContext,
            nearText = nearText,
            displayId = effDisplayId
        ).toString()
    }

    private fun waitForCondition(
        untilText: String?,
        untilGone: String?,
        untilFrameChanged: String?,
        timeoutMs: Int,
        maxDepth: Int,
        returnSnapshot: Boolean,
        displayId: Int = 0
    ): JSONObject {
        ensureScreenReady(displayId, allowUnlock = true)
        val (w, h) = screenSizeForDisplay(displayId)
        val svc = a11y(enableOnDemand = true)
            ?: throw IllegalStateException("desktop_wait_for requires Accessibility Service")
        val started = SystemClock.uptimeMillis()
        val deadline = started + timeoutMs.coerceIn(100, 15000).toLong()
        var delayMs = 150L
        var lastHash = ""

        while (true) {
            var matched = false
            var matchedSnap: JSONObject? = null
            if (!untilText.isNullOrBlank()) {
                val res = svc.findElements(w, h, text = untilText, first = true, countOnly = true, displayId = displayId)
                matched = res.optInt("total_matches", 0) > 0
            } else if (!untilGone.isNullOrBlank()) {
                val res = svc.findElements(w, h, text = untilGone, first = true, countOnly = true, displayId = displayId)
                matched = res.optInt("total_matches", 0) == 0
            } else if (!untilFrameChanged.isNullOrBlank()) {
                val snap = svc.captureSnapshot(w, h, maxDepth, interactiveOnly = false, compact = true, displayId = displayId)
                lastHash = snap.optString("frame_hash", "")
                matched = lastHash.isNotEmpty() && lastHash != untilFrameChanged
                if (matched && returnSnapshot) matchedSnap = snap
            } else {
                throw IllegalArgumentException("desktop_wait_for requires until_text, until_gone, or until_frame_changed")
            }

            if (matched) {
                val out = JSONObject().apply {
                    put("ok", true)
                    put("matched", true)
                    put("display_id", displayId)
                    put("elapsed_ms", SystemClock.uptimeMillis() - started)
                    if (lastHash.isNotEmpty()) put("frame_hash", lastHash)
                }
                if (returnSnapshot) {
                    val snap = matchedSnap ?: svc.captureSnapshot(w, h, maxDepth, interactiveOnly = false, compact = true, displayId = displayId)
                    out.put("snapshot", snap)
                }
                return out
            }

            val remaining = deadline - SystemClock.uptimeMillis()
            if (remaining <= 0L) {
                return JSONObject().apply {
                    put("ok", false)
                    put("matched", false)
                    put("timed_out", true)
                    put("elapsed_ms", SystemClock.uptimeMillis() - started)
                    if (lastHash.isNotEmpty()) put("frame_hash", lastHash)
                }
            }
            Thread.sleep(minOf(delayMs, remaining))
            delayMs = (delayMs * 2L).coerceAtMost(500L)
        }
    }

    private fun execWaitFor(args: JSONObject): String {
        val untilText = args.optString("until_text", "").ifBlank { null }
        val untilGone = args.optString("until_gone", "").ifBlank { null }
        val untilFrameChanged = args.optString("until_frame_changed", "").ifBlank { null }
        val timeoutMs = args.optInt("timeout_ms", 3000)
        val maxDepth = args.optInt("max_depth", 10).coerceIn(1, 25)
        val returnSnapshot = args.optBoolean("return_snapshot", false)
        val displayId = resolveDisplayId(args)
        return waitForCondition(untilText, untilGone, untilFrameChanged, timeoutMs, maxDepth, returnSnapshot, displayId).toString()
    }

    private fun execFocusWindow(args: JSONObject): String {
        val target = args.optString("app", "").ifBlank {
            args.optString("target", "").ifBlank { args.optString("window_id", "") }
        }.trim()
        if (target.isEmpty()) throw IllegalArgumentException("Missing 'app' or 'target' for desktop_focus_window")
        val openArgs = JSONObject().put("target", target)
        if (args.has("screen")) openArgs.put("screen", args.optInt("screen"))
        if (args.has("virtual_display")) openArgs.put("virtual_display", args.optBoolean("virtual_display"))
        if (args.has("mute_audio")) openArgs.put("mute_audio", args.optBoolean("mute_audio"))
        return execOpen(openArgs)
    }

    private data class SettleOutcome(
        val skipped: Boolean,
        val effectVerified: Boolean?,
        val frameHashChanged: Boolean?,
        val eventSeen: Boolean,
        val elapsedMs: Long
    )

    private fun isDeviceLocked(): Boolean {
        val km = context.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        return km.isKeyguardLocked
    }

    private data class GuardA11yResolution(
        val svc: ForgeDockAccessibilityService?,
        val guardBlind: Boolean,
        val topPackage: String?,
        val wokenForHighRisk: Boolean
    )

    private fun resolveGuardA11y(
        displayId: Int,
        forceWake: Boolean = false
    ): GuardA11yResolution {
        val existing = a11y(enableOnDemand = false)
        if (existing != null) {
            return GuardA11yResolution(existing, guardBlind = false, topPackage = null, wokenForHighRisk = false)
        }
        if (forceWake) {
            val woken = a11y(enableOnDemand = true)
            return GuardA11yResolution(woken, guardBlind = (woken == null), topPackage = null, wokenForHighRisk = false)
        }
        val topPkg = runCatching { shizuku()?.getTopPackage(displayId) }.getOrNull()?.ifBlank { null }
        if (SensitiveScreenGuard.isHighRiskPackage(topPkg)) {
            MeshClientService.appendLog(
                "Sensitive Guard: waking on-demand A11y for high-risk pkg=$topPkg (display=$displayId)"
            )
            val woken = a11y(enableOnDemand = true)
            return GuardA11yResolution(
                svc = woken,
                guardBlind = (woken == null),
                topPackage = topPkg,
                wokenForHighRisk = (woken != null)
            )
        }
        return GuardA11yResolution(null, guardBlind = true, topPackage = topPkg, wokenForHighRisk = false)
    }

    private fun attachGuardTelemetry(out: JSONObject, guardRes: GuardA11yResolution) {
        if (guardRes.guardBlind) {
            out.put("guard_blind", true)
            guardRes.topPackage?.let { out.put("top_package", it) }
        }
        if (guardRes.wokenForHighRisk) {
            out.put("guard_woken_a11y", true)
        }
    }

    private fun settleAfterAction(
        svc: ForgeDockAccessibilityService?,
        beforeHash: String?,
        actionUptimeMs: Long,
        settleMs: Int,
        skipSettle: Boolean,
        displayId: Int = 0
    ): SettleOutcome {
        if (skipSettle || settleMs <= 0 || svc == null || beforeHash.isNullOrEmpty() || beforeHash == "empty") {
            return SettleOutcome(
                skipped = true,
                effectVerified = null,
                frameHashChanged = null,
                eventSeen = false,
                elapsedMs = 0L
            )
        }
        val (w, h) = screenSizeForDisplay(displayId)
        val started = SystemClock.uptimeMillis()
        val deadline = started + settleMs.coerceIn(50, 1500).toLong()
        var eventSeen = false
        var hashChanged = false
        var delayMs = 70L

        while (true) {
            val remaining = deadline - SystemClock.uptimeMillis()
            if (remaining <= 0L) break
            Thread.sleep(minOf(delayMs, remaining))
            if (ForgeDockAccessibilityService.lastA11yEventUptimeMs() >= actionUptimeMs) {
                eventSeen = true
            }
            val curHash = svc.computeStableFrameHash(w, h, displayId)
            if (curHash != beforeHash) {
                hashChanged = true
                break
            }
            if (eventSeen) {
                val extra = minOf(70L, (deadline - SystemClock.uptimeMillis()).coerceAtLeast(0L))
                if (extra > 0L) Thread.sleep(extra)
                val settledHash = svc.computeStableFrameHash(w, h, displayId)
                if (settledHash != beforeHash) {
                    hashChanged = true
                }
                break
            }
            delayMs = (delayMs + 40L).coerceAtMost(140L)
        }

        val elapsed = (SystemClock.uptimeMillis() - started).coerceAtLeast(0L)
        return SettleOutcome(
            skipped = false,
            effectVerified = hashChanged || eventSeen,
            frameHashChanged = hashChanged,
            eventSeen = eventSeen,
            elapsedMs = elapsed
        )
    }

    private fun attachSettleFields(out: JSONObject, settle: SettleOutcome) {
        if (!settle.skipped) {
            settle.effectVerified?.let { out.put("effect_verified", it) }
            settle.frameHashChanged?.let { out.put("frame_hash_changed", it) }
            out.put("settle_ms_elapsed", settle.elapsedMs)
        }
    }

    private fun execClickAt(args: JSONObject): String {
        val x = args.optDouble("x", -1.0)
        val y = args.optDouble("y", -1.0)
        if (x < 0 || y < 0) throw IllegalArgumentException("Missing x/y (0..1000)")
        val count = args.optInt("count", 1).coerceIn(1, 3)
        val button = args.optString("button", "left").lowercase()
        val durationMs = args.optInt("duration_ms", 0)
        val isLongPress = button == "right" || durationMs >= 300
        val holdMs = if (durationMs >= 300) durationMs else 600
        val displayId = resolveDisplayId(args)
        ensureScreenReady(displayId, allowUnlock = true)
        val (px, py) = toPixel(x, y, displayId)
        val (w, h) = screenSizeForDisplay(displayId)
        val szEngine = shizuku()
        val guardRes = resolveGuardA11y(displayId, forceWake = (szEngine == null))
        val activeA11y = guardRes.svc

        if (activeA11y != null) {
            val hit = activeA11y.hitTestNode(px, py, w, h, displayId)
            val targetCtx = SensitiveScreenGuard.TargetContext(
                selfText = hit?.selfText.orEmpty(),
                selfDesc = hit?.selfDesc.orEmpty(),
                rowText = hit?.rowText.orEmpty(),
                isPassword = hit?.isPassword ?: false,
                targetSummary = hit?.selfText?.ifBlank { hit.selfDesc }.orEmpty().ifBlank { "click_at(${x.toInt()},${y.toInt()})" }
            )
            SensitiveScreenGuard.checkOrThrow(
                activeA11y, w, h, args, targetCtx,
                isLockscreen = (displayId == 0 && isDeviceLocked()),
                displayId = displayId
            )
        }

        val skipSettle = args.optBoolean("skip_settle", false) || isLongPress
        val settleMs = args.optInt("settle_ms", 450).coerceIn(0, 1500)
        val beforeHash = if (!skipSettle && settleMs > 0 && activeA11y != null) {
            activeA11y.computeStableFrameHash(w, h, displayId).takeIf { it != "empty" }
        } else null
        val actionUptimeMs = SystemClock.uptimeMillis()

        val engine = szEngine?.let { sz ->
            val ok = if (isLongPress) {
                sz.injectLongPress(px, py, holdMs, displayId)
            } else {
                sz.injectTapDisplay(px, py, count, displayId)
            }
            if (!ok) throw IllegalStateException("Shizuku tap/long-press failed")
            "shizuku"
        } ?: activeA11y?.let { svc ->
            if (displayId > 0) {
                throw IllegalStateException("Virtual display #$displayId touch injection requires Shizuku engine")
            }
            val ok = if (isLongPress) {
                svc.swipePixel(px, py, px, py, holdMs)
            } else {
                svc.clickAtPixel(px, py, count)
            }
            if (!ok) throw IllegalStateException("Accessibility gesture tap failed")
            "accessibility"
        } ?: throw IllegalStateException("No control engine active")

        val settle = settleAfterAction(activeA11y, beforeHash, actionUptimeMs, settleMs, skipSettle, displayId)

        val res = JSONObject().apply {
            put("ok", true)
            put("action", if (isLongPress) "long_press" else "click_at")
            put("engine", engine)
            put("display_id", displayId)
            put("pixel", JSONArray().put(px.toInt()).put(py.toInt()))
            attachGuardTelemetry(this, guardRes)
            attachSettleFields(this, settle)
        }
        return maybeAttachPostScreenshot(res, args, 400, overrideDisplayId = displayId)
    }

    private fun execClickRef(args: JSONObject): String {
        val refId = args.optString("ref_id", "")
        val svc = a11y(enableOnDemand = true)
            ?: throw IllegalStateException("desktop_click(ref_id) requires Accessibility snapshot; use desktop_click_at(x,y) in Shizuku Stealth mode")
        val cached = svc.getCachedRef(refId) ?: throw IllegalArgumentException("Unknown or stale ref_id: $refId")
        val displayId = cached.displayId
        ensureScreenReady(displayId, allowUnlock = true)
        val (w, h) = screenSizeForDisplay(displayId)
        val info = svc.inspectRef(refId, w, h)
        val targetCtx = SensitiveScreenGuard.TargetContext(
            selfText = info?.selfText.orEmpty().ifBlank { cached.text },
            selfDesc = info?.selfDesc.orEmpty(),
            rowText = info?.rowText.orEmpty(),
            isPassword = info?.isPassword ?: false,
            targetSummary = info?.selfText?.ifBlank { info.selfDesc }.orEmpty().ifBlank { cached.text.ifBlank { refId } }
        )
        SensitiveScreenGuard.checkOrThrow(
            svc, w, h, args, targetCtx,
            isLockscreen = (displayId == 0 && isDeviceLocked()),
            displayId = displayId
        )

        val bounds = info?.bounds ?: cached.bounds
        val px = bounds.centerX().toFloat()
        val py = bounds.centerY().toFloat()

        val skipSettle = args.optBoolean("skip_settle", false)
        val settleMs = args.optInt("settle_ms", 450).coerceIn(0, 1500)
        val beforeHash = if (!skipSettle && settleMs > 0) svc.computeStableFrameHash(w, h, displayId) else null
        val actionUptimeMs = SystemClock.uptimeMillis()

        val engine = shizuku()?.let { sz ->
            if (!sz.injectTapDisplay(px, py, 1, displayId)) {
                throw IllegalStateException("Shizuku tap on $refId (display=$displayId) failed")
            }
            "shizuku"
        } ?: run {
            if (displayId > 0) {
                if (!svc.performActionClickRef(refId)) {
                    throw IllegalStateException("Virtual display #$displayId click on $refId requires Shizuku or clickable node")
                }
                "accessibility_action"
            } else {
                if (!svc.clickAtPixel(px, py, 1)) throw IllegalStateException("Tap on $refId failed")
                "accessibility"
            }
        }

        var settle = settleAfterAction(svc, beforeHash, actionUptimeMs, settleMs, skipSettle, displayId)
        var fallbackUsed: String? = null
        if (!settle.skipped && settle.effectVerified == false && !settle.eventSeen && info?.inWebView != true && engine != "accessibility_action") {
            val fbUptime = SystemClock.uptimeMillis()
            if (svc.performActionClickRef(refId)) {
                fallbackUsed = "a11y_action_click"
                settle = settleAfterAction(svc, beforeHash, fbUptime, settleMs.coerceAtMost(350), false, displayId)
            }
        }

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "click")
            put("ref_id", refId)
            put("display_id", displayId)
            put("engine", engine)
            if (fallbackUsed != null) put("fallback_used", fallbackUsed)
            attachSettleFields(this, settle)
        }
        return maybeAttachPostScreenshot(res, args, 350, overrideDisplayId = displayId)
    }

    private fun execScrollAt(args: JSONObject): String {
        val x = args.optDouble("x", 500.0)
        val y = args.optDouble("y", 500.0)
        val dir = args.optString("direction", "down").lowercase()
        val amount = args.optInt("amount", 3).coerceIn(1, 20)
        val delta = (amount * 90.0).coerceAtMost(420.0)

        val (x2, y2) = when (dir) {
            "down" -> Pair(x, (y - delta).coerceIn(50.0, 950.0))
            "up" -> Pair(x, (y + delta).coerceIn(50.0, 950.0))
            "right" -> Pair((x - delta).coerceIn(50.0, 950.0), y)
            "left" -> Pair((x + delta).coerceIn(50.0, 950.0), y)
            else -> Pair(x, (y - delta).coerceIn(50.0, 950.0))
        }
        return performSwipe(x, y, x2, y2, 260, 0, args)
    }

    private fun execDrag(args: JSONObject): String {
        val x1 = args.optDouble("from_x", 500.0)
        val y1 = args.optDouble("from_y", 700.0)
        val x2 = args.optDouble("to_x", 500.0)
        val y2 = args.optDouble("to_y", 300.0)
        val dur = args.optInt("duration_ms", 360).coerceIn(60, 4500)
        val holdMs = args.optInt("hold_ms", 0).coerceIn(0, 2000)
        return performSwipe(x1, y1, x2, y2, dur, holdMs, args)
    }

    private fun execPinch(args: JSONObject): String {
        val cxNorm = args.optDouble("cx", args.optDouble("x", 500.0))
        val cyNorm = args.optDouble("cy", args.optDouble("y", 500.0))
        val startNorm = args.optDouble("start_dist", 200.0).coerceIn(20.0, 900.0)
        val endNorm = args.optDouble("end_dist", 500.0).coerceIn(20.0, 900.0)
        val dur = args.optInt("duration_ms", 420).coerceIn(100, 3000)
        val displayId = resolveDisplayId(args)
        ensureScreenReady(displayId, allowUnlock = true)

        val (w, _) = screenSizeForDisplay(displayId)
        val (cx, cy) = toPixel(cxNorm, cyNorm, displayId)
        val startPx = ((startNorm / 1000.0) * w).toFloat()
        val endPx = ((endNorm / 1000.0) * w).toFloat()

        val sz = shizuku() ?: throw IllegalStateException("Pinch gesture requires Shizuku engine")
        if (!sz.injectPinch(cx, cy, startPx, endPx, dur, displayId)) {
            throw IllegalStateException("Shizuku pinch failed")
        }
        val res = JSONObject().apply {
            put("ok", true)
            put("action", "pinch")
            put("engine", "shizuku")
            put("display_id", displayId)
        }
        return maybeAttachPostScreenshot(res, args, 350, overrideDisplayId = displayId)
    }

    private fun performSwipe(
        x1: Double,
        y1: Double,
        x2: Double,
        y2: Double,
        durationMs: Int,
        holdMs: Int,
        args: JSONObject
    ): String {
        val displayId = resolveDisplayId(args)
        ensureScreenReady(displayId, allowUnlock = true)
        val (px1, py1) = toPixel(x1, y1, displayId)
        val (px2, py2) = toPixel(x2, y2, displayId)
        val engine = shizuku()?.let { sz ->
            if (!sz.injectSwipeHuman(px1, py1, px2, py2, durationMs, holdMs, displayId)) {
                throw IllegalStateException("Shizuku swipe failed")
            }
            "shizuku"
        } ?: a11y(enableOnDemand = true)?.let { svc ->
            if (displayId > 0) {
                throw IllegalStateException("Virtual display #$displayId swipe requires Shizuku engine")
            }
            if (!svc.swipePixel(px1, py1, px2, py2, durationMs)) {
                throw IllegalStateException("Accessibility swipe failed")
            }
            "accessibility"
        } ?: throw IllegalStateException("No control engine active")

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "swipe")
            put("engine", engine)
            put("display_id", displayId)
        }
        return maybeAttachPostScreenshot(res, args, 350, overrideDisplayId = displayId)
    }

    private fun execInputText(args: JSONObject): String {
        val text = args.optString("text", "")
        val refId = args.optString("ref_id", "").ifBlank { null }
        var displayId = resolveDisplayId(args)
        val hasCoords = args.has("x") && args.has("y")
        val szEngine = shizuku()
        val guardRes = resolveGuardA11y(displayId, forceWake = (refId != null) || (szEngine == null))
        val guardA11y = guardRes.svc

        if (guardA11y != null && refId != null) {
            guardA11y.getCachedRef(refId)?.let { cached ->
                displayId = cached.displayId
            }
        }
        ensureScreenReady(displayId, allowUnlock = true)

        if (guardA11y != null) {
            val (gw, gh) = screenSizeForDisplay(displayId)
            val targetInfo = when {
                refId != null -> guardA11y.inspectRef(refId, gw, gh)
                hasCoords -> {
                    val (tx, ty) = toPixel(args.optDouble("x"), args.optDouble("y"), displayId)
                    guardA11y.hitTestNode(tx, ty, gw, gh, displayId)
                }
                else -> null
            }
            val isPwd = (targetInfo?.isPassword == true) || guardA11y.isFocusedNodePassword(displayId)
            val targetCtx = SensitiveScreenGuard.TargetContext(
                selfText = targetInfo?.selfText.orEmpty(),
                selfDesc = targetInfo?.selfDesc.orEmpty(),
                rowText = targetInfo?.rowText.orEmpty(),
                isPassword = isPwd,
                targetSummary = targetInfo?.selfText?.ifBlank { targetInfo.selfDesc }.orEmpty().ifBlank { "input_text" }
            )
            SensitiveScreenGuard.checkOrThrow(
                guardA11y, gw, gh, args, targetCtx,
                isLockscreen = (displayId == 0 && isDeviceLocked()),
                displayId = displayId
            )
        }

        if (hasCoords) {
            val (px, py) = toPixel(args.optDouble("x"), args.optDouble("y"), displayId)
            szEngine?.injectTapDisplay(px, py, 1, displayId)
                ?: if (displayId == 0) guardA11y?.clickAtPixel(px, py, 1) else null
            Thread.sleep(150)
        }

        // Prefer active Accessibility ACTION_SET_TEXT (zero clipboard touch; works on VirtualDisplay via windowsOnAllDisplays)
        if (guardA11y != null && guardA11y.setTextOnFocusedOrRef(refId, text, displayId)) {
            if (args.optBoolean("submit", false)) {
                Thread.sleep(80)
                szEngine?.injectKeyEventDisplay(KeyEvent.KEYCODE_ENTER, displayId)
            }
            val res = JSONObject().apply {
                put("ok", true)
                put("action", "input_text")
                put("display_id", displayId)
                put("engine", "accessibility_direct")
                put("length", text.length)
                attachGuardTelemetry(this, guardRes)
            }
            return maybeAttachPostScreenshot(res, args, 350, overrideDisplayId = displayId)
        }

        val isAsciiSimple = text.all { it.code in 32..126 && it != '\'' && it != '"' && it != '$' }
        val engine = if (szEngine != null) {
            if (isAsciiSimple) {
                if (displayId > 0) {
                    val escaped = text.replace("\\", "\\\\").replace("'", "'\\''")
                    val out = szEngine.execShell("input -d $displayId text '$escaped'", 8)
                    if (!out.startsWith("EXIT_CODE:0")) {
                        throw IllegalStateException("Shizuku virtual-display input text failed: ${out.take(120)}")
                    }
                } else {
                    if (!szEngine.inputText(text)) {
                        throw IllegalStateException("Shizuku input text failed")
                    }
                }
            } else {
                // CJK-safe: preserve previous clipboard, paste via KEYCODE_PASTE, then restore
                val prevClip = readClipboardOnMain()
                setClipboardOnMain(text)
                Thread.sleep(60)
                szEngine.injectKeyEventDisplay(KeyEvent.KEYCODE_PASTE, displayId)
                Thread.sleep(120)
                if (prevClip.isNotEmpty() && prevClip != text) {
                    setClipboardOnMain(prevClip)
                }
            }
            if (args.optBoolean("submit", false)) {
                Thread.sleep(80)
                szEngine.injectKeyEventDisplay(KeyEvent.KEYCODE_ENTER, displayId)
            }
            "shizuku"
        } else {
            val svc = guardA11y ?: throw IllegalStateException("No control engine active")
            if (!svc.setTextOnFocusedOrRef(refId, text, displayId)) {
                setClipboardOnMain(text)
                throw IllegalStateException("Could not set text directly; copied to clipboard instead")
            }
            "accessibility"
        }

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "input_text")
            put("display_id", displayId)
            put("engine", engine)
            put("length", text.length)
            attachGuardTelemetry(this, guardRes)
        }
        return maybeAttachPostScreenshot(res, args, 350, overrideDisplayId = displayId)
    }

    private fun execPress(args: JSONObject): String {
        val combo = args.optString("combo", "").trim()
        val lower = combo.lowercase()

        // Virtual / screen control pseudo-keys
        if (lower == "close_virtual_display") {
            val released = releaseVirtualDisplay()
            return JSONObject().put("ok", true).put("action", "close_virtual_display").put("released", released).toString()
        }
        if (lower == "unmute_virtual_apps") {
            val restored = restoreMutedVirtualPackages()
            return JSONObject().put("ok", true).put("action", "unmute_virtual_apps").put("restored", restored).toString()
        }
        if (lower == "wake") {
            val sz = shizuku() ?: throw IllegalStateException("Wake requires Shizuku engine")
            sz.injectKeyEvent(KeyEvent.KEYCODE_WAKEUP)
            return JSONObject().put("ok", true).put("action", "wake").put("engine", "shizuku").toString()
        }
        if (lower == "unlock") {
            val unlocked = ensureScreenReady(0, allowUnlock = true)
            return JSONObject().put("ok", unlocked).put("action", "unlock").put("unlocked", unlocked).toString()
        }

        val keyCode = when (lower) {
            "back", "escape", "esc" -> KeyEvent.KEYCODE_BACK
            "home", "meta", "super" -> KeyEvent.KEYCODE_HOME
            "recents", "overview", "appswitch" -> KeyEvent.KEYCODE_APP_SWITCH
            "enter", "return" -> KeyEvent.KEYCODE_ENTER
            "backspace", "bs" -> KeyEvent.KEYCODE_DEL
            "delete", "del" -> KeyEvent.KEYCODE_FORWARD_DEL
            "tab" -> KeyEvent.KEYCODE_TAB
            "space", "spacebar" -> KeyEvent.KEYCODE_SPACE
            "volumeup", "vol_up" -> KeyEvent.KEYCODE_VOLUME_UP
            "volumedown", "vol_down" -> KeyEvent.KEYCODE_VOLUME_DOWN
            "power" -> KeyEvent.KEYCODE_POWER
            "paste", "ctrl+v", "cmd+v" -> KeyEvent.KEYCODE_PASTE
            "copy", "ctrl+c", "cmd+c" -> KeyEvent.KEYCODE_COPY
            else -> KeyEvent.keyCodeFromString("KEYCODE_${combo.uppercase()}")
        }

        val displayId = resolveDisplayId(args)
        val engine = shizuku()?.let { sz ->
            if (keyCode == KeyEvent.KEYCODE_UNKNOWN) throw IllegalArgumentException("Unknown key combo: $combo")
            sz.injectKeyEventDisplay(keyCode, displayId)
            "shizuku"
        } ?: a11y(enableOnDemand = true)?.let { svc ->
            if (displayId > 0) {
                throw IllegalStateException("Virtual display #$displayId key press requires Shizuku engine")
            }
            val global = when (lower) {
                "back", "escape", "esc" -> AccessibilityService.GLOBAL_ACTION_BACK
                "home", "meta", "super" -> AccessibilityService.GLOBAL_ACTION_HOME
                "recents", "overview" -> AccessibilityService.GLOBAL_ACTION_RECENTS
                "notifications" -> AccessibilityService.GLOBAL_ACTION_NOTIFICATIONS
                else -> -1
            }
            if (global < 0 || !svc.performGlobalAction(global)) {
                throw IllegalStateException("Key '$combo' requires Shizuku engine on Android")
            }
            "accessibility"
        } ?: throw IllegalStateException("No control engine active")

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "press")
            put("combo", combo)
            put("display_id", displayId)
            put("engine", engine)
        }
        return maybeAttachPostScreenshot(res, args, 300, overrideDisplayId = displayId)
    }

    private fun execClickText(args: JSONObject): JSONObject {
        val text = args.optString("text", "").ifBlank { null }
        val nearText = args.optString("near_text", "").ifBlank { null }
        if (text == null && nearText == null) {
            throw IllegalArgumentException("click_text requires 'text' or 'near_text'")
        }
        val role = args.optString("role", "").ifBlank { null }
        val nativeId = args.optString("native_id", "").ifBlank { null }
        val rootRef = args.optString("root_ref", "").ifBlank { null }
        val exact = args.optBoolean("exact", false)
        val nth = args.optInt("nth", 0).coerceIn(0, 20)
        val visibleOnly = args.optBoolean("visible_only", true)
        val optional = args.optBoolean("optional", false)
        val count = args.optInt("count", 1).coerceIn(1, 3)
        val timeoutMs = args.optInt("timeout_ms", 2000).coerceIn(100, 15000)

        val requestedDisplayId = resolveDisplayId(args)
        val svc = a11y(enableOnDemand = true)
            ?: throw IllegalStateException("click_text requires Accessibility Service")
        val displayId = rootRef?.let { svc.getCachedRef(it)?.displayId } ?: requestedDisplayId
        ensureScreenReady(displayId, allowUnlock = true)
        val (w, h) = screenSizeForDisplay(displayId)

        val started = SystemClock.uptimeMillis()
        val deadline = started + timeoutMs.toLong()
        var delayMs = 150L
        var resolved: ForgeDockAccessibilityService.ResolvedTextTarget? = null

        while (true) {
            resolved = svc.resolveTextTarget(
                screenW = w,
                screenH = h,
                text = text,
                nearText = nearText,
                role = role,
                nativeId = nativeId,
                exact = exact,
                rootRef = rootRef,
                nth = nth,
                visibleOnly = visibleOnly,
                displayId = displayId
            )
            if (resolved != null) break
            val remaining = deadline - SystemClock.uptimeMillis()
            if (remaining <= 0L) break
            Thread.sleep(minOf(delayMs, remaining))
            delayMs = (delayMs * 2L).coerceAtMost(400L)
        }

        val elapsed = SystemClock.uptimeMillis() - started
        if (resolved == null) {
            if (optional) {
                return JSONObject().apply {
                    put("ok", true)
                    put("action", "click_text")
                    put("matched", false)
                    put("skipped", true)
                    put("elapsed_ms", elapsed)
                }
            }
            throw IllegalStateException("click_text timed out: text='${text.orEmpty()}', near_text='${nearText.orEmpty()}'")
        }

        val targetDisplayId = resolved.displayId
        val (tw, th) = if (targetDisplayId != displayId) screenSizeForDisplay(targetDisplayId) else Pair(w, h)
        val info = svc.inspectRef(resolved.refId, tw, th)
        val targetCtx = SensitiveScreenGuard.TargetContext(
            selfText = info?.selfText.orEmpty().ifBlank { resolved.label },
            selfDesc = info?.selfDesc.orEmpty(),
            rowText = resolved.rowText.ifBlank { info?.rowText.orEmpty() },
            isPassword = info?.isPassword ?: false,
            targetSummary = resolved.label.ifBlank { info?.selfText.orEmpty() }
        )
        SensitiveScreenGuard.checkOrThrow(
            svc, tw, th, args, targetCtx,
            isLockscreen = (targetDisplayId == 0 && isDeviceLocked()),
            displayId = targetDisplayId
        )

        val skipSettle = args.optBoolean("skip_settle", false)
        val settleMs = args.optInt("settle_ms", 450).coerceIn(0, 1500)
        val beforeHash = if (!skipSettle && settleMs > 0) svc.computeStableFrameHash(tw, th, targetDisplayId) else null
        val actionUptimeMs = SystemClock.uptimeMillis()

        val px = resolved.bounds.centerX().toFloat()
        val py = resolved.bounds.centerY().toFloat()
        val engine = shizuku()?.let { sz ->
            if (!sz.injectTapDisplay(px, py, count, targetDisplayId)) {
                throw IllegalStateException("Shizuku tap failed for click_text(${resolved.label})")
            }
            "shizuku"
        } ?: run {
            if (targetDisplayId > 0) {
                if (!svc.performActionClickRef(resolved.refId)) {
                    throw IllegalStateException("Virtual display #$targetDisplayId click_text(${resolved.label}) requires Shizuku or clickable node")
                }
                "accessibility_action"
            } else {
                if (!svc.clickAtPixel(px, py, count)) {
                    throw IllegalStateException("Accessibility tap failed for click_text(${resolved.label})")
                }
                "accessibility"
            }
        }

        var settle = settleAfterAction(svc, beforeHash, actionUptimeMs, settleMs, skipSettle, targetDisplayId)
        var fallbackUsed: String? = null
        if (!settle.skipped && settle.effectVerified == false && !settle.eventSeen && count == 1 && info?.inWebView != true && engine != "accessibility_action") {
            val fbUptime = SystemClock.uptimeMillis()
            if (svc.performActionClickRef(resolved.refId)) {
                fallbackUsed = "a11y_action_click"
                settle = settleAfterAction(svc, beforeHash, fbUptime, settleMs.coerceAtMost(350), false, targetDisplayId)
            }
        }

        return JSONObject().apply {
            put("ok", true)
            put("action", "click_text")
            put("matched", true)
            put("ref_id", resolved.refId)
            put("display_id", targetDisplayId)
            if (resolved.label.isNotEmpty()) put("label", resolved.label)
            if (resolved.rowText.isNotEmpty()) put("row_text", resolved.rowText)
            put("center_1000", JSONArray().put(resolved.centerNormX).put(resolved.centerNormY))
            put("engine", engine)
            if (fallbackUsed != null) put("fallback_used", fallbackUsed)
            attachSettleFields(this, settle)
            put("elapsed_ms", elapsed)
        }
    }

    private fun execBatch(args: JSONObject): String {
        val steps = args.optJSONArray("steps") ?: throw IllegalArgumentException("Missing 'steps'")
        if (steps.length() > 12) {
            throw IllegalArgumentException("'steps' supports at most 12 actions per batch (got ${steps.length()})")
        }
        val dryRun = args.optBoolean("dry_run", false)
        val count = steps.length()
        val planPreview = JSONArray()
        for (i in 0 until count) {
            val step = steps.getJSONObject(i)
            val action = step.optString("action", "")
            when (action) {
                "click" -> {
                    if (step.optString("ref_id", "").isEmpty()) {
                        throw IllegalArgumentException("step[$i] 'click' requires 'ref_id'")
                    }
                }
                "click_text" -> {
                    val hasText = step.optString("text", "").isNotBlank()
                    val hasNear = step.optString("near_text", "").isNotBlank()
                    if (!hasText && !hasNear) {
                        throw IllegalArgumentException("step[$i] 'click_text' requires 'text' or 'near_text'")
                    }
                }
                "click_at", "scroll_at" -> {
                    if (!step.has("x") || !step.has("y")) {
                        throw IllegalArgumentException("step[$i] '$action' requires numeric 'x' and 'y'")
                    }
                }
                "drag", "swipe", "pinch", "wait" -> {}
                "type", "input_paste" -> {
                    if (!step.has("text")) {
                        throw IllegalArgumentException("step[$i] '$action' requires 'text'")
                    }
                }
                "press" -> {
                    if (step.optString("combo", "").isEmpty()) {
                        throw IllegalArgumentException("step[$i] 'press' requires 'combo'")
                    }
                }
                "open_app", "focus_window" -> {
                    val target = step.optString("app", "").ifBlank {
                        step.optString("target", "").ifBlank {
                            args.optString("app", "").ifBlank { args.optString("target", "") }
                        }
                    }
                    if (target.isBlank()) {
                        throw IllegalArgumentException("step[$i] '$action' requires 'app' or 'target'")
                    }
                }
                "expect_text", "expect_gone" -> {
                    if (step.optString("text", "").isBlank()) {
                        throw IllegalArgumentException("step[$i] '$action' requires 'text'")
                    }
                }
                else -> throw IllegalArgumentException("Unsupported batch action on Android: $action")
            }
            planPreview.put(JSONObject().apply {
                put("index", i)
                put("action", action)
                put("valid", true)
            })
        }

        if (dryRun) {
            return JSONObject().apply {
                put("ok", true)
                put("status", "dry_run_ok")
                put("dry_run", true)
                put("validated_steps", planPreview.length())
                put("plan", planPreview)
            }.toString()
        }

        // Thermal circuit breaker: refuse heavy batch automation at SEVERE or higher
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val (thermalCode, thermalName) = currentThermalInfo()
            if (thermalCode >= PowerManager.THERMAL_STATUS_SEVERE) {
                val battIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
                val tempC = readBatteryTempC(battIntent)
                val tempNote = tempC?.let { ", battery_temp_c=$it" }.orEmpty()
                throw IllegalStateException(
                    "THERMAL_THROTTLE_BLOCKED: device thermal_status=$thermalName (code=$thermalCode$tempNote); desktop_batch refused to prevent overheating"
                )
            }
        }

        val completed = JSONArray()
        val stepResults = JSONArray()
        val started = System.currentTimeMillis()
        val parentApprovedHash = args.optString(SensitiveScreenGuard.APPROVED_HASH_KEY, "").trim()
        val hasResumeStep = args.has(SensitiveScreenGuard.RESUME_STEP_KEY)
        val resumeFromStep = args.optInt(SensitiveScreenGuard.RESUME_STEP_KEY, 0).coerceIn(0, count)
        val hasParentSettleMs = args.has("settle_ms")
        val parentSettleMs = args.optInt("settle_ms", 450)
        val hasParentSkipSettle = args.has("skip_settle")
        val parentSkipSettle = args.optBoolean("skip_settle", false)
        val hasParentScreen = args.has("screen")
        val parentScreen = args.optInt("screen", 0)
        val hasParentVirtualDisplay = args.has("virtual_display")
        val parentVirtualDisplay = args.optBoolean("virtual_display", false)

        for (i in resumeFromStep until count) {
            val rawStep = steps.getJSONObject(i)
            val step = JSONObject(rawStep.toString())
            // Never trust caller-supplied guard tokens nested inside batch steps
            step.remove(SensitiveScreenGuard.APPROVED_HASH_KEY)
            step.remove(SensitiveScreenGuard.RESUME_STEP_KEY)
            val allowApprovedHash = parentApprovedHash.isNotEmpty() && (!hasResumeStep || i == resumeFromStep)
            if (allowApprovedHash) {
                step.put(SensitiveScreenGuard.APPROVED_HASH_KEY, parentApprovedHash)
            }
            if (hasParentSettleMs && !step.has("settle_ms")) {
                step.put("settle_ms", parentSettleMs)
            }
            if (hasParentSkipSettle && !step.has("skip_settle")) {
                step.put("skip_settle", parentSkipSettle)
            }
            if (hasParentScreen && !step.has("screen")) {
                step.put("screen", parentScreen)
            }
            if (hasParentVirtualDisplay && !step.has("virtual_display")) {
                step.put("virtual_display", parentVirtualDisplay)
            }
            val action = step.optString("action", "")
            val stepOut = JSONObject().apply {
                put("index", i)
                put("action", action)
                put("status", "ok")
            }
            try {
                when (action) {
                    "click" -> {
                        val c = JSONObject(execClickRef(step))
                        if (c.has("effect_verified")) stepOut.put("effect_verified", c.optBoolean("effect_verified"))
                        if (c.has("fallback_used")) stepOut.put("fallback_used", c.optString("fallback_used"))
                        if (c.has("settle_ms_elapsed")) stepOut.put("settle_ms_elapsed", c.optLong("settle_ms_elapsed"))
                    }
                    "click_text" -> {
                        val ct = execClickText(step)
                        stepOut.put("status", if (ct.optBoolean("skipped", false)) "skipped" else "ok")
                        stepOut.put("matched", ct.optBoolean("matched", false))
                        if (ct.has("label")) stepOut.put("label", ct.optString("label"))
                        if (ct.has("row_text")) stepOut.put("row_text", ct.optString("row_text"))
                        if (ct.has("center_1000")) stepOut.put("center_1000", ct.optJSONArray("center_1000"))
                        if (ct.has("effect_verified")) stepOut.put("effect_verified", ct.optBoolean("effect_verified"))
                        if (ct.has("fallback_used")) stepOut.put("fallback_used", ct.optString("fallback_used"))
                        if (ct.has("settle_ms_elapsed")) stepOut.put("settle_ms_elapsed", ct.optLong("settle_ms_elapsed"))
                        stepOut.put("elapsed_ms", ct.optLong("elapsed_ms", 0L))
                    }
                    "click_at" -> {
                        val ca = JSONObject(execClickAt(step))
                        if (ca.has("effect_verified")) stepOut.put("effect_verified", ca.optBoolean("effect_verified"))
                        if (ca.has("settle_ms_elapsed")) stepOut.put("settle_ms_elapsed", ca.optLong("settle_ms_elapsed"))
                        if (ca.optBoolean("guard_blind", false)) stepOut.put("guard_blind", true)
                    }
                    "scroll_at" -> execScrollAt(step)
                    "drag", "swipe" -> execDrag(step)
                    "pinch" -> execPinch(step)
                    "type", "input_paste" -> {
                        val inp = JSONObject(execInputText(step))
                        if (inp.optBoolean("guard_blind", false)) stepOut.put("guard_blind", true)
                    }
                    "press" -> execPress(step)
                    "wait" -> {
                        val ms = step.optLong("ms", 300L).coerceIn(0L, 15000L)
                        Thread.sleep(ms)
                        stepOut.put("ms", ms)
                    }
                    "open_app", "focus_window" -> {
                        val target = step.optString("app", "").ifBlank {
                            step.optString("target", "").ifBlank {
                                args.optString("app", "").ifBlank { args.optString("target", "") }
                            }
                        }
                        val openArgs = JSONObject().put("target", target)
                        if (step.has("screen")) openArgs.put("screen", step.optInt("screen"))
                        if (step.has("virtual_display")) openArgs.put("virtual_display", step.optBoolean("virtual_display"))
                        if (step.has("mute_audio")) openArgs.put("mute_audio", step.optBoolean("mute_audio"))
                        val opened = JSONObject(execOpen(openArgs))
                        stepOut.put("opened", opened.optString("opened", target))
                        stepOut.put("engine", opened.optString("engine", ""))
                        stepOut.put("display_id", opened.optInt("display_id", 0))
                        if (opened.has("audio_muted")) stepOut.put("audio_muted", opened.optBoolean("audio_muted"))
                    }
                    "expect_text" -> {
                        val q = step.optString("text", "")
                        val tmo = step.optInt("timeout_ms", 3000)
                        val wRes = waitForCondition(
                            untilText = q,
                            untilGone = null,
                            untilFrameChanged = null,
                            timeoutMs = tmo,
                            maxDepth = 10,
                            returnSnapshot = false,
                            displayId = resolveDisplayId(step)
                        )
                        if (!wRes.optBoolean("matched", false)) {
                            throw IllegalStateException("step[$i] expect_text timed out: $q")
                        }
                        stepOut.put("status", "matched")
                        stepOut.put("text", q)
                        stepOut.put("elapsed_ms", wRes.optLong("elapsed_ms", 0L))
                    }
                    "expect_gone" -> {
                        val q = step.optString("text", "")
                        val tmo = step.optInt("timeout_ms", 3000)
                        val wRes = waitForCondition(
                            untilText = null,
                            untilGone = q,
                            untilFrameChanged = null,
                            timeoutMs = tmo,
                            maxDepth = 10,
                            returnSnapshot = false,
                            displayId = resolveDisplayId(step)
                        )
                        if (!wRes.optBoolean("matched", false)) {
                            throw IllegalStateException("step[$i] expect_gone timed out: $q")
                        }
                        stepOut.put("status", "matched")
                        stepOut.put("text", q)
                        stepOut.put("elapsed_ms", wRes.optLong("elapsed_ms", 0L))
                    }
                    else -> throw IllegalArgumentException("Unsupported batch action on Android: $action")
                }
            } catch (e: IllegalStateException) {
                val msg = e.message.orEmpty()
                if (msg.startsWith(SensitiveScreenGuard.ERROR_PREFIX_BLOCKED)) {
                    val rawJson = msg.removePrefix(SensitiveScreenGuard.ERROR_PREFIX_BLOCKED).trim()
                    val enriched = runCatching { JSONObject(rawJson) }.getOrNull()
                    if (enriched != null) {
                        enriched.put("failed_step_index", i)
                        enriched.put("completed_steps_count", completed.length())
                        enriched.put("total_steps", count)
                        throw IllegalStateException(SensitiveScreenGuard.ERROR_PREFIX_BLOCKED + enriched.toString())
                    }
                }
                throw e
            }
            completed.put(action)
            stepResults.put(stepOut)
        }
        val res = JSONObject().apply {
            put("ok", true)
            if (resumeFromStep > 0) put("resumed_from_step", resumeFromStep)
            put("completed_steps", completed)
            put("step_results", stepResults)
            put("elapsed_ms", System.currentTimeMillis() - started)
        }
        return maybeAttachPostScreenshot(res, args, 350)
    }

    private fun execListApps(args: JSONObject): String {
        val filter = args.optString("app", "").lowercase()
        val pm = context.packageManager
        val launchIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val infos = pm.queryIntentActivities(launchIntent, 0)
        val arr = JSONArray()
        for (ri in infos) {
            val label = ri.loadLabel(pm).toString()
            val pkg = ri.activityInfo.packageName
            if (filter.isEmpty() || label.lowercase().contains(filter) || pkg.lowercase().contains(filter)) {
                arr.put(JSONObject().apply {
                    put("name", label)
                    put("package", pkg)
                })
            }
        }
        return JSONObject().put("apps", arr).put("count", arr.length()).toString()
    }

    private fun execCloseApp(args: JSONObject): String {
        val raw = args.optString("app", "").ifBlank { throw IllegalArgumentException("Missing package name in 'app'") }
        val pkg = resolvePackageByLabel(raw).replace(Regex("[^a-zA-Z0-9._]"), "")
        if (pkg.isEmpty()) throw IllegalArgumentException("Invalid package name: $raw")
        val sz = shizuku() ?: throw IllegalStateException("Closing/freezing apps requires Shizuku")
        val freeze = args.optBoolean("freeze", false)
        val (mode, out) = if (freeze) {
            val freezeOut = sz.execShell("am freeze $pkg", 5)
            if (freezeOut.startsWith("EXIT_CODE:0")) {
                Pair("freeze", freezeOut)
            } else {
                Pair("set_inactive", sz.execShell("am set-inactive $pkg true", 5))
            }
        } else {
            Pair("force_stop", sz.execShell("am force-stop $pkg", 5))
        }
        restoreMutedVirtualPackages(pkg)
        return JSONObject()
            .put("ok", true)
            .put("package", pkg)
            .put("mode", mode)
            .put("output", out)
            .toString()
    }

    private fun resolvePackageByLabel(labelOrPkg: String): String {
        val pm = context.packageManager
        if (pm.getLaunchIntentForPackage(labelOrPkg) != null) return labelOrPkg
        val query = labelOrPkg.lowercase()
        val launchIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val infos = pm.queryIntentActivities(launchIntent, 0)
        var partialMatch: String? = null
        for (ri in infos) {
            val label = ri.loadLabel(pm).toString().lowercase()
            val pkg = ri.activityInfo.packageName
            if (label == query) return pkg
            if (partialMatch == null && (label.contains(query) || pkg.lowercase().contains(query))) {
                partialMatch = pkg
            }
        }
        return partialMatch ?: labelOrPkg
    }

    private fun execOpen(args: JSONObject): String {
        val rawTarget = args.optString("target", "").trim()
        if (rawTarget.isEmpty()) throw IllegalArgumentException("Missing 'target'")
        val displayId = resolveDisplayId(args)
        ensureScreenReady(displayId, allowUnlock = true)

        val isUri = rawTarget.contains("://")
        val resolved = if (isUri) rawTarget else resolvePackageByLabel(rawTarget)

        // 1. Prefer Shizuku `am start` to bypass Android 14 / MIUI Background Activity Launch (BAL)
        val szEngine = shizuku()
        if (szEngine != null) {
            val muteRequested = displayId > 0 && !isUri && args.optBoolean("mute_audio", true)
            val muted = if (muteRequested) muteVirtualPackage(szEngine, resolved) else false
            if (szEngine.launchApp(resolved, displayId)) {
                return JSONObject()
                    .put("ok", true)
                    .put("opened", resolved)
                    .put("engine", "shizuku")
                    .put("display_id", displayId)
                    .apply { if (displayId > 0 && !isUri) put("audio_muted", muted) }
                    .toString()
            }
            if (muted) {
                restoreMutedVirtualPackages(resolved)
            }
            if (displayId > 0) {
                throw IllegalStateException("Failed to launch '$resolved' on virtual display #$displayId via Shizuku")
            }
        } else if (displayId > 0) {
            throw IllegalStateException("Launching '$resolved' on virtual display #$displayId requires Shizuku engine")
        }

        // 2. Fallback to Context.startActivity
        val intent = if (isUri) {
            Intent(Intent.ACTION_VIEW, Uri.parse(resolved))
        } else {
            context.packageManager.getLaunchIntentForPackage(resolved)
                ?: throw IllegalArgumentException("App package not found: $rawTarget")
        }
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)
        context.startActivity(intent)
        return JSONObject()
            .put("ok", true)
            .put("opened", resolved)
            .put("engine", "activity")
            .put("display_id", 0)
            .toString()
    }

    private fun execNotify(args: JSONObject): String {
        val title = args.optString("title", "ForgeDock")
        val body = args.optString("body", "")
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val chId = "forgedock_alerts"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm.createNotificationChannel(NotificationChannel(chId, "ForgeDock Alerts", NotificationManager.IMPORTANCE_HIGH))
        }
        val n = NotificationCompat.Builder(context, chId)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .build()
        nm.notify((System.currentTimeMillis() % 100000).toInt(), n)
        return JSONObject().put("ok", true).toString()
    }

    private fun execClipboard(args: JSONObject): String {
        val action = args.optString("action", "read").lowercase()
        return if (action == "write") {
            val text = args.optString("text", "")
            setClipboardOnMain(text)
            JSONObject().put("ok", true).put("written", text.length).toString()
        } else {
            val txt = readClipboardOnMain()
            JSONObject().put("ok", true).put("text", txt).toString()
        }
    }

    private fun execShell(args: JSONObject): String {
        val cmd = args.optString("command", "")
        val timeout = args.optInt("timeout_sec", 8).coerceIn(1, 20)
        val sz = shizuku()
        val output = if (sz != null) {
            sz.execShell(cmd, timeout)
        } else {
            val proc = ProcessBuilder("sh", "-c", cmd).redirectErrorStream(true).start()
            val text = proc.inputStream.bufferedReader().readText()
            proc.waitFor(timeout.toLong(), TimeUnit.SECONDS)
            "EXIT_CODE:${proc.exitValue()}\n$text"
        }
        return JSONObject().put("status", "exited").put("output", output).toString()
    }

    private fun setClipboardOnMain(text: String) {
        val latch = CountDownLatch(1)
        Handler(Looper.getMainLooper()).post {
            runCatching {
                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("ForgeDock", text))
            }
            latch.countDown()
        }
        latch.await(2, TimeUnit.SECONDS)
    }

    private fun readClipboardOnMain(): String {
        val latch = CountDownLatch(1)
        var text = ""
        Handler(Looper.getMainLooper()).post {
            runCatching {
                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                text = cm.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
            }
            latch.countDown()
        }
        latch.await(2, TimeUnit.SECONDS)
        return text
    }
}
