package com.forgedock.node.exec

import android.accessibilityservice.AccessibilityService
import android.app.ActivityManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.StatFs
import android.os.SystemClock
import android.util.Base64
import android.util.DisplayMetrics
import android.view.KeyEvent
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import com.forgedock.node.EngineMode
import com.forgedock.node.NodeConfig
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.a11y.compressBitmapToJpeg
import com.forgedock.node.shizuku.IShizukuControl
import com.forgedock.node.shizuku.ShizukuManager
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class AndroidToolExecutor(private val context: Context) {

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

    private fun mode(): EngineMode = NodeConfig.load(context).engineMode

    private fun shizuku(): IShizukuControl? {
        if (mode() == EngineMode.ACCESSIBILITY_ONLY) return null
        return ShizukuManager.ensureBound(context)
    }

    private fun a11y(): ForgeDockAccessibilityService? {
        if (mode() == EngineMode.SHIZUKU_ONLY) return null
        return ForgeDockAccessibilityService.instance
    }

    private fun toPixel(normX: Double, normY: Double): Pair<Float, Float> {
        val (w, h) = screenSize()
        val px = ((normX.coerceIn(0.0, 1000.0) / 1000.0) * w).toFloat()
        val py = ((normY.coerceIn(0.0, 1000.0) / 1000.0) * h).toFloat()
        return Pair(px, py)
    }

    fun execute(tool: String, args: JSONObject): String {
        return when (tool) {
            "ops_sys_info" -> execSysInfo()
            "desktop_screenshot", "pc_screenshot" -> execScreenshot(args).toString()
            "desktop_snapshot" -> execSnapshot(args)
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

        val battIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = battIntent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = battIntent?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
        val batteryPct = if (level >= 0 && scale > 0) (level * 100 / scale) else -1

        return JSONObject().apply {
            put("hostname", "${Build.MANUFACTURER} ${Build.MODEL}")
            put("os_name", "Android")
            put("os_version", "${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
            put("arch", Build.SUPPORTED_ABIS.firstOrNull() ?: "arm64-v8a")
            put("uptime_sec", SystemClock.elapsedRealtime() / 1000L)
            put("screen", "${w}x${h}")
            put("battery_pct", batteryPct)
            put("engine_mode", mode().name)
            put("shizuku_ready", shizuku() != null)
            put("accessibility_ready", a11y() != null)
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

    private fun execScreenshot(args: JSONObject): JSONObject {
        val maxEdge = args.optInt("max_edge", 1280).coerceIn(320, 4096)
        val quality = args.optInt("jpeg_quality", 72).coerceIn(30, 95)

        // 1. Prefer Shizuku screencap (stealth: works with Accessibility OFF!)
        shizuku()?.let { sz ->
            val pngBytes = runCatching { sz.takeScreenshotPng() }.getOrNull()
            if (pngBytes != null && pngBytes.isNotEmpty()) {
                val bmp = BitmapFactory.decodeByteArray(pngBytes, 0, pngBytes.size)
                if (bmp != null) {
                    val (jpeg, w, h) = try {
                        compressBitmapToJpeg(bmp, maxEdge, quality)
                    } finally {
                        bmp.recycle()
                    }
                    return JSONObject().apply {
                        put("status", "ok")
                        put("engine", "shizuku")
                        put("coord_space", "0..1000")
                        put("width", w)
                        put("height", h)
                        put("base64", Base64.encodeToString(jpeg, Base64.NO_WRAP))
                    }
                }
            }
        }

        // 2. Fallback to Android 11+ AccessibilityService.takeScreenshot
        a11y()?.takeScreenshotJpeg(maxEdge, quality)?.let { (jpeg, w, h) ->
            return JSONObject().apply {
                put("status", "ok")
                put("engine", "accessibility")
                put("coord_space", "0..1000")
                put("width", w)
                put("height", h)
                put("base64", Base64.encodeToString(jpeg, Base64.NO_WRAP))
            }
        }

        throw IllegalStateException("Screenshot unavailable: authorize Shizuku (recommended) or enable Accessibility Service (Android 11+)")
    }

    private fun maybeAttachPostScreenshot(result: JSONObject, args: JSONObject, defaultWaitMs: Int): String {
        if (args.optBoolean("return_screenshot", false)) {
            val waitMs = args.optInt("post_action_wait_ms", defaultWaitMs).coerceIn(0, 5000)
            if (waitMs > 0) Thread.sleep(waitMs.toLong())
            runCatching { execScreenshot(args) }.onSuccess { shot ->
                result.put("post_action_screenshot", shot)
            }
        }
        return result.toString()
    }

    private fun execSnapshot(args: JSONObject): String {
        val (w, h) = screenSize()
        val maxDepth = args.optInt("max_depth", 10).coerceIn(1, 25)
        val interactiveOnly = args.optBoolean("interactive_only", true)

        a11y()?.let { svc ->
            return svc.captureSnapshot(w, h, maxDepth, interactiveOnly).toString()
        }

        // Shizuku Stealth fallback: uiautomator dump XML
        shizuku()?.let { sz ->
            val xml = sz.dumpUiXml()
            return JSONObject().apply {
                put("engine", "shizuku_uiautomator")
                put("tree_status", if (xml.contains("<node")) "rich" else "empty")
                put("coord_space", "0..1000")
                put("xml", xml.take(24000))
            }.toString()
        }

        throw IllegalStateException("Neither Accessibility Service nor Shizuku is active")
    }

    private fun execClickAt(args: JSONObject): String {
        val x = args.optDouble("x", -1.0)
        val y = args.optDouble("y", -1.0)
        if (x < 0 || y < 0) throw IllegalArgumentException("Missing x/y (0..1000)")
        val count = args.optInt("count", 1).coerceIn(1, 3)
        val (px, py) = toPixel(x, y)

        val engine = shizuku()?.let { sz ->
            if (!sz.injectTap(px, py, count)) throw IllegalStateException("Shizuku tap failed")
            "shizuku"
        } ?: a11y()?.let { svc ->
            if (!svc.clickAtPixel(px, py, count)) throw IllegalStateException("Accessibility gesture tap failed")
            "accessibility"
        } ?: throw IllegalStateException("No control engine active")

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "click_at")
            put("engine", engine)
            put("pixel", JSONArray().put(px.toInt()).put(py.toInt()))
        }
        return maybeAttachPostScreenshot(res, args, 400)
    }

    private fun execClickRef(args: JSONObject): String {
        val refId = args.optString("ref_id", "")
        val svc = a11y() ?: throw IllegalStateException("desktop_click(ref_id) requires Accessibility snapshot; use desktop_click_at(x,y) in Shizuku Stealth mode")
        val cached = svc.getCachedRef(refId) ?: throw IllegalArgumentException("Unknown or stale ref_id: $refId")
        val px = cached.bounds.centerX().toFloat()
        val py = cached.bounds.centerY().toFloat()

        val engine = shizuku()?.let { sz ->
            sz.injectTap(px, py, 1)
            "shizuku"
        } ?: run {
            if (!svc.clickAtPixel(px, py, 1)) throw IllegalStateException("Tap on $refId failed")
            "accessibility"
        }

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "click")
            put("ref_id", refId)
            put("engine", engine)
        }
        return maybeAttachPostScreenshot(res, args, 350)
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
        return performSwipe(x, y, x2, y2, 260, args)
    }

    private fun execDrag(args: JSONObject): String {
        val x1 = args.optDouble("from_x", 500.0)
        val y1 = args.optDouble("from_y", 700.0)
        val x2 = args.optDouble("to_x", 500.0)
        val y2 = args.optDouble("to_y", 300.0)
        val dur = args.optInt("duration_ms", 320).coerceIn(60, 4000)
        return performSwipe(x1, y1, x2, y2, dur, args)
    }

    private fun performSwipe(x1: Double, y1: Double, x2: Double, y2: Double, durationMs: Int, args: JSONObject): String {
        val (px1, py1) = toPixel(x1, y1)
        val (px2, py2) = toPixel(x2, y2)
        val engine = shizuku()?.let { sz ->
            if (!sz.injectSwipe(px1, py1, px2, py2, durationMs)) throw IllegalStateException("Shizuku swipe failed")
            "shizuku"
        } ?: a11y()?.let { svc ->
            if (!svc.swipePixel(px1, py1, px2, py2, durationMs)) throw IllegalStateException("Accessibility swipe failed")
            "accessibility"
        } ?: throw IllegalStateException("No control engine active")

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "swipe")
            put("engine", engine)
        }
        return maybeAttachPostScreenshot(res, args, 350)
    }

    private fun execInputText(args: JSONObject): String {
        val text = args.optString("text", "")
        val refId = args.optString("ref_id", "").ifBlank { null }
        val hasCoords = args.has("x") && args.has("y")
        if (hasCoords) {
            val (px, py) = toPixel(args.optDouble("x"), args.optDouble("y"))
            shizuku()?.injectTap(px, py, 1) ?: a11y()?.clickAtPixel(px, py, 1)
            Thread.sleep(150)
        }

        val isAsciiSimple = text.all { it.code in 32..126 && it != '\'' && it != '"' && it != '$' }
        val engine = if (shizuku() != null) {
            val sz = shizuku()!!
            if (isAsciiSimple) {
                sz.inputText(text)
            } else {
                // CJK-safe: copy to clipboard and inject hardware KEYCODE_PASTE (279)
                setClipboardOnMain(text)
                Thread.sleep(60)
                sz.injectKeyEvent(KeyEvent.KEYCODE_PASTE)
            }
            if (args.optBoolean("submit", false)) {
                Thread.sleep(80)
                sz.injectKeyEvent(KeyEvent.KEYCODE_ENTER)
            }
            "shizuku"
        } else {
            val svc = a11y() ?: throw IllegalStateException("No control engine active")
            if (!svc.setTextOnFocusedOrRef(refId, text)) {
                setClipboardOnMain(text)
                throw IllegalStateException("Could not set text directly; copied to clipboard instead")
            }
            "accessibility"
        }

        val res = JSONObject().apply {
            put("ok", true)
            put("action", "input_text")
            put("engine", engine)
            put("length", text.length)
        }
        return maybeAttachPostScreenshot(res, args, 350)
    }

    private fun execPress(args: JSONObject): String {
        val combo = args.optString("combo", "").trim()
        val lower = combo.lowercase()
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

        val engine = shizuku()?.let { sz ->
            if (keyCode == KeyEvent.KEYCODE_UNKNOWN) throw IllegalArgumentException("Unknown key combo: $combo")
            sz.injectKeyEvent(keyCode)
            "shizuku"
        } ?: a11y()?.let { svc ->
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
            put("engine", engine)
        }
        return maybeAttachPostScreenshot(res, args, 300)
    }

    private fun execBatch(args: JSONObject): String {
        val steps = args.optJSONArray("steps") ?: throw IllegalArgumentException("Missing 'steps'")
        val count = steps.length().coerceAtMost(12)
        val completed = JSONArray()
        val started = System.currentTimeMillis()
        for (i in 0 until count) {
            val step = steps.getJSONObject(i)
            val action = step.optString("action", "")
            when (action) {
                "click" -> execClickRef(step)
                "click_at" -> execClickAt(step)
                "scroll_at" -> execScrollAt(step)
                "type", "input_paste" -> execInputText(step)
                "press" -> execPress(step)
                "wait" -> Thread.sleep(step.optLong("ms", 300L).coerceIn(0L, 5000L))
                else -> throw IllegalArgumentException("Unsupported batch action on Android: $action")
            }
            completed.put(action)
        }
        val res = JSONObject().apply {
            put("ok", true)
            put("completed_steps", completed)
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
        val pkg = args.optString("app", "").ifBlank { throw IllegalArgumentException("Missing package name in 'app'") }
        val sz = shizuku() ?: throw IllegalStateException("Force-stopping apps requires Shizuku")
        val out = sz.execShell("am force-stop $pkg", 5)
        return JSONObject().put("ok", true).put("package", pkg).put("output", out).toString()
    }

    private fun execOpen(args: JSONObject): String {
        val target = args.optString("target", "").trim()
        if (target.isEmpty()) throw IllegalArgumentException("Missing 'target'")
        val intent = if (target.startsWith("http://") || target.startsWith("https://")) {
            Intent(Intent.ACTION_VIEW, Uri.parse(target))
        } else {
            context.packageManager.getLaunchIntentForPackage(target)
                ?: throw IllegalArgumentException("App package not found: $target")
        }
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
        return JSONObject().put("ok", true).put("opened", target).toString()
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
