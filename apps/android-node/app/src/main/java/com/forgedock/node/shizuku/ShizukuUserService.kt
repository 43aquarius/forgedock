package com.forgedock.node.shizuku

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.hardware.input.InputManager
import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import java.io.ByteArrayOutputStream
import java.lang.reflect.Method
import java.util.concurrent.TimeUnit
import kotlin.math.PI
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sin
import kotlin.system.exitProcess

/**
 * Privileged Shizuku UserService running as UID 2000 (`shell`).
 * Injects hardware-level MotionEvents/KeyEvents via InputManager reflection (5-15ms, no fork),
 * supports displayId routing for Android VirtualDisplay, human-like swipe curves,
 * multi-touch pinch, BAL-free app launch, and lock-screen PIN unlock.
 */
class ShizukuUserService : IShizukuControl.Stub() {

    private val inputManager: InputManager? by lazy {
        runCatching {
            val getInstance = InputManager::class.java.getMethod("getInstance")
            getInstance.invoke(null) as? InputManager
        }.getOrNull()
    }

    private val injectMethod: Method? by lazy {
        runCatching {
            InputManager::class.java.getMethod(
                "injectInputEvent",
                InputEvent::class.java,
                Int::class.javaPrimitiveType
            )
        }.getOrNull()
    }

    private val setDisplayIdMethod: Method? by lazy {
        runCatching {
            InputEvent::class.java.getMethod("setDisplayId", Int::class.javaPrimitiveType)
        }.getOrNull()
    }

    private fun applyDisplayId(event: InputEvent, displayId: Int) {
        if (displayId > 0) {
            runCatching { setDisplayIdMethod?.invoke(event, displayId) }
        }
    }

    private fun injectEvent(event: InputEvent, displayId: Int = 0): Boolean {
        val im = inputManager ?: return false
        val method = injectMethod ?: return false
        applyDisplayId(event, displayId)
        return runCatching {
            // INJECT_INPUT_EVENT_MODE_WAIT_FOR_FINISH = 2
            (method.invoke(im, event, 2) as? Boolean) ?: true
        }.getOrDefault(false)
    }

    override fun destroy() {
        exitProcess(0)
    }

    override fun ping(): Boolean = true

    override fun injectTap(x: Float, y: Float, count: Int): Boolean {
        return injectTapDisplay(x, y, count, 0)
    }

    override fun injectTapDisplay(x: Float, y: Float, count: Int, displayId: Int): Boolean {
        val taps = count.coerceIn(1, 3)
        var ok = true
        for (i in 0 until taps) {
            val downTime = SystemClock.uptimeMillis()
            val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, x, y, 0).apply {
                source = InputDevice.SOURCE_TOUCHSCREEN
            }
            val up = MotionEvent.obtain(downTime, downTime + 25L, MotionEvent.ACTION_UP, x, y, 0).apply {
                source = InputDevice.SOURCE_TOUCHSCREEN
            }
            val injected = injectEvent(down, displayId) && injectEvent(up, displayId)
            down.recycle()
            up.recycle()
            if (!injected) {
                val dispFlag = if (displayId > 0) "-d $displayId " else ""
                ok = runShell("input ${dispFlag}tap ${x.toInt()} ${y.toInt()}", 5).first == 0
            }
            if (i + 1 < taps) Thread.sleep(60)
        }
        return ok
    }

    override fun injectLongPress(x: Float, y: Float, durationMs: Int, displayId: Int): Boolean {
        val dur = durationMs.coerceIn(250, 5000).toLong()
        val downTime = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, x, y, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val firstOk = injectEvent(down, displayId)
        down.recycle()
        if (!firstOk) {
            val dispFlag = if (displayId > 0) "-d $displayId " else ""
            return runShell("input ${dispFlag}swipe ${x.toInt()} ${y.toInt()} ${x.toInt()} ${y.toInt()} $dur", 8).first == 0
        }
        Thread.sleep(dur)
        val up = MotionEvent.obtain(downTime, SystemClock.uptimeMillis(), MotionEvent.ACTION_UP, x, y, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val upOk = injectEvent(up, displayId)
        up.recycle()
        return upOk
    }

    override fun injectSwipe(x1: Float, y1: Float, x2: Float, y2: Float, durationMs: Int): Boolean {
        return injectSwipeHuman(x1, y1, x2, y2, durationMs, 0, 0)
    }

    override fun injectSwipeHuman(
        x1: Float,
        y1: Float,
        x2: Float,
        y2: Float,
        durationMs: Int,
        holdMs: Int,
        displayId: Int
    ): Boolean {
        val dur = durationMs.coerceIn(50, 4500)
        val hold = holdMs.coerceIn(0, 2000)
        val steps = max(8, dur / 14)
        val downTime = SystemClock.uptimeMillis()

        val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, x1, y1, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val firstOk = injectEvent(down, displayId)
        down.recycle()
        if (!firstOk) {
            val dispFlag = if (displayId > 0) "-d $displayId " else ""
            return runShell("input ${dispFlag}swipe ${x1.toInt()} ${y1.toInt()} ${x2.toInt()} ${y2.toInt()} $dur", 8).first == 0
        }

        if (hold > 0) {
            Thread.sleep(hold.toLong())
        }

        val dx = x2 - x1
        val dy = y2 - y1
        val dist = hypot(dx.toDouble(), dy.toDouble()).toFloat().coerceAtLeast(1f)
        // Unit perpendicular vector for subtle human micro-arc (<= 1.5px, 0 at endpoints)
        val perpX = -dy / dist
        val perpY = dx / dist
        val jitterAmp = if (dist > 60f) 1.4f else 0f

        val stepDelay = (dur.toLong() / steps).coerceAtLeast(8L)
        for (i in 1..steps) {
            val t = i.toFloat() / steps.toFloat()
            val inv = 1f - t
            val eased = 1f - inv * inv * inv // cubic ease-out
            val wobble = (sin(t * PI) * jitterAmp).toFloat()
            val cx = x1 + dx * eased + perpX * wobble
            val cy = y1 + dy * eased + perpY * wobble
            val now = SystemClock.uptimeMillis()
            val move = MotionEvent.obtain(downTime, now, MotionEvent.ACTION_MOVE, cx, cy, 0).apply {
                source = InputDevice.SOURCE_TOUCHSCREEN
            }
            injectEvent(move, displayId)
            move.recycle()
            Thread.sleep(stepDelay)
        }

        val up = MotionEvent.obtain(downTime, SystemClock.uptimeMillis(), MotionEvent.ACTION_UP, x2, y2, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val upOk = injectEvent(up, displayId)
        up.recycle()
        return upOk
    }

    override fun injectPinch(
        cx: Float,
        cy: Float,
        startDist: Float,
        endDist: Float,
        durationMs: Int,
        displayId: Int
    ): Boolean {
        val dur = durationMs.coerceIn(100, 3000)
        val steps = max(8, dur / 16)
        val halfStart = (startDist / 2f).coerceAtLeast(10f)
        val halfEnd = (endDist / 2f).coerceAtLeast(10f)
        val downTime = SystemClock.uptimeMillis()

        val props = arrayOf(
            MotionEvent.PointerProperties().apply {
                id = 0
                toolType = MotionEvent.TOOL_TYPE_FINGER
            },
            MotionEvent.PointerProperties().apply {
                id = 1
                toolType = MotionEvent.TOOL_TYPE_FINGER
            }
        )
        val coords = arrayOf(
            MotionEvent.PointerCoords().apply {
                x = cx - halfStart
                y = cy
                pressure = 1f
                size = 1f
            },
            MotionEvent.PointerCoords().apply {
                x = cx + halfStart
                y = cy
                pressure = 1f
                size = 1f
            }
        )

        fun obtainMulti(eventTime: Long, action: Int, count: Int): MotionEvent {
            return MotionEvent.obtain(
                downTime, eventTime, action, count, props, coords,
                0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0
            )
        }

        val p0Down = obtainMulti(downTime, MotionEvent.ACTION_DOWN, 1)
        val ok0 = injectEvent(p0Down, displayId)
        p0Down.recycle()
        if (!ok0) return false

        val p1DownAction = MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        val p1Down = obtainMulti(SystemClock.uptimeMillis(), p1DownAction, 2)
        injectEvent(p1Down, displayId)
        p1Down.recycle()

        val stepDelay = (dur.toLong() / steps).coerceAtLeast(10L)
        for (i in 1..steps) {
            val t = i.toFloat() / steps.toFloat()
            val inv = 1f - t
            val eased = 1f - inv * inv * inv
            val half = halfStart + (halfEnd - halfStart) * eased
            coords[0].x = cx - half
            coords[1].x = cx + half
            val move = obtainMulti(SystemClock.uptimeMillis(), MotionEvent.ACTION_MOVE, 2)
            injectEvent(move, displayId)
            move.recycle()
            Thread.sleep(stepDelay)
        }

        val p1UpAction = MotionEvent.ACTION_POINTER_UP or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        val p1Up = obtainMulti(SystemClock.uptimeMillis(), p1UpAction, 2)
        injectEvent(p1Up, displayId)
        p1Up.recycle()

        val p0Up = obtainMulti(SystemClock.uptimeMillis(), MotionEvent.ACTION_UP, 1)
        val okUp = injectEvent(p0Up, displayId)
        p0Up.recycle()
        return okUp
    }

    override fun injectKeyEvent(keyCode: Int): Boolean {
        return injectKeyEventDisplay(keyCode, 0)
    }

    override fun injectKeyEventDisplay(keyCode: Int, displayId: Int): Boolean {
        val now = SystemClock.uptimeMillis()
        val down = KeyEvent(
            now, now, KeyEvent.ACTION_DOWN, keyCode, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD
        )
        val up = KeyEvent(
            now, now + 15L, KeyEvent.ACTION_UP, keyCode, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD
        )
        if (injectEvent(down, displayId) && injectEvent(up, displayId)) {
            return true
        }
        val dispFlag = if (displayId > 0) "-d $displayId " else ""
        return runShell("input ${dispFlag}keyevent $keyCode", 5).first == 0
    }

    override fun getTopPackage(displayId: Int): String {
        val dispRegex = Regex("mDisplayId=(\\d+)")
        val pkgRegex = Regex("u\\d+\\s+([a-zA-Z0-9._]+)/")
        val (_, winOut) = runShell(
            "dumpsys window displays 2>/dev/null | grep -E 'mDisplayId=|mCurrentFocus=|mFocusedApp='",
            3
        )
        var curDisplay = -1
        var focusedAppPkg = ""
        for (rawLine in winOut.lineSequence()) {
            val line = rawLine.trim()
            val dispMatch = dispRegex.find(line)
            if (dispMatch != null) {
                curDisplay = dispMatch.groupValues[1].toIntOrNull() ?: -1
                continue
            }
            val matchesDisplay = (curDisplay == displayId) || (displayId <= 0 && curDisplay < 0)
            if (!matchesDisplay) continue
            if (line.contains("mCurrentFocus=")) {
                val pkg = pkgRegex.find(line)?.groupValues?.getOrNull(1).orEmpty()
                if (pkg.isNotEmpty()) return pkg
            } else if (line.contains("mFocusedApp=") && focusedAppPkg.isEmpty()) {
                val pkg = pkgRegex.find(line)?.groupValues?.getOrNull(1).orEmpty()
                if (pkg.isNotEmpty()) focusedAppPkg = pkg
            }
        }
        if (focusedAppPkg.isNotEmpty()) return focusedAppPkg
        if (displayId <= 0) {
            val (_, actOut) = runShell(
                "dumpsys activity activities 2>/dev/null | grep -E 'topResumedActivity|mResumedActivity' | head -n 4",
                3
            )
            for (line in actOut.lineSequence()) {
                val pkg = pkgRegex.find(line)?.groupValues?.getOrNull(1).orEmpty()
                if (pkg.isNotEmpty()) return pkg
            }
        }
        return ""
    }

    override fun inputText(text: String): Boolean {
        val escaped = text
            .replace("\\", "\\\\")
            .replace("'", "'\\''")
        return runShell("input text '$escaped'", 8).first == 0
    }

    override fun unlockWithPin(pin: String): Boolean {
        if (pin.isEmpty()) return false
        val allDigits = pin.all { it in '0'..'9' }
        if (allDigits) {
            for (ch in pin) {
                val kc = KeyEvent.KEYCODE_0 + (ch - '0')
                if (!injectKeyEvent(kc)) return false
                Thread.sleep(75)
            }
        } else {
            if (!inputText(pin)) return false
            Thread.sleep(100)
        }
        injectKeyEvent(KeyEvent.KEYCODE_ENTER)
        return true
    }

    override fun launchApp(packageOrUri: String, displayId: Int): Boolean {
        val target = packageOrUri.trim()
        if (target.isEmpty()) return false
        val dispFlag = if (displayId > 0) "--display $displayId " else ""
        if (target.contains("://")) {
            val escaped = target.replace("'", "'\\''")
            val cmd = "am start ${dispFlag}-a android.intent.action.VIEW -d '$escaped' </dev/null >/dev/null 2>&1"
            return runShell(cmd, 6).first == 0
        }
        val safePkg = target.replace(Regex("[^a-zA-Z0-9._]"), "")
        if (safePkg.isEmpty()) return false
        val (_, resolved) = runShell(
            "cmd package resolve-activity --brief -c android.intent.category.LAUNCHER $safePkg 2>/dev/null | tail -n 1",
            4
        )
        val comp = resolved.trim()
        if (comp.contains("/") && !comp.contains(" ")) {
            val res = runShell("am start ${dispFlag}-a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10200000 -n $comp </dev/null >/dev/null 2>&1", 6)
            if (res.first == 0) return true
        }
        // `monkey` cannot target secondary/virtual displays; fail closed instead of launching onto display 0.
        if (displayId > 0) return false
        val monkeyCmd = "monkey -p $safePkg -c android.intent.category.LAUNCHER 1 </dev/null >/dev/null 2>&1"
        return runShell(monkeyCmd, 6).first == 0
    }

    override fun takeScreenshotPng(): ByteArray {
        return takeScreenshotPngDisplay(0)
    }

    private fun takeScreenshotPngDisplay(displayId: Int): ByteArray {
        val cmd = if (displayId > 0) arrayOf("screencap", "-d", displayId.toString(), "-p")
        else arrayOf("screencap", "-p")
        val proc = ProcessBuilder(*cmd).start()
        val out = ByteArrayOutputStream()
        proc.inputStream.use { it.copyTo(out) }
        proc.waitFor(10, TimeUnit.SECONDS)
        return out.toByteArray()
    }

    override fun takeScreenshotJpeg(maxEdge: Int, quality: Int): ByteArray {
        return takeScreenshotJpegDisplay(maxEdge, quality, 0)
    }

    override fun takeScreenshotJpegDisplay(maxEdge: Int, quality: Int, displayId: Int): ByteArray {
        val png = takeScreenshotPngDisplay(displayId)
        if (png.isEmpty()) return ByteArray(0)
        val bmp = BitmapFactory.decodeByteArray(png, 0, png.size) ?: return ByteArray(0)
        return try {
            val origW = bmp.width
            val origH = bmp.height
            val longEdge = maxOf(origW, origH)
            val capped = maxEdge.coerceIn(320, 2048)
            val scaled = if (longEdge > capped && longEdge > 0) {
                val ratio = capped.toFloat() / longEdge.toFloat()
                val nw = (origW * ratio).toInt().coerceAtLeast(1)
                val nh = (origH * ratio).toInt().coerceAtLeast(1)
                Bitmap.createScaledBitmap(bmp, nw, nh, true)
            } else {
                bmp
            }
            val jpegOut = ByteArrayOutputStream()
            scaled.compress(Bitmap.CompressFormat.JPEG, quality.coerceIn(30, 92), jpegOut)
            if (scaled !== bmp) scaled.recycle()
            jpegOut.toByteArray()
        } finally {
            bmp.recycle()
        }
    }

    override fun execShell(command: String, timeoutSec: Int): String {
        val (code, output) = runShell(command, timeoutSec.coerceIn(1, 30))
        return "EXIT_CODE:$code\n$output"
    }

    override fun dumpUiXml(): String {
        val (_, out) = runShell("uiautomator dump /dev/tty 2>/dev/null", 8)
        val xmlStart = out.indexOf("<?xml")
        return if (xmlStart >= 0) out.substring(xmlStart) else out
    }

    private fun runShell(command: String, timeoutSec: Int): Pair<Int, String> {
        return try {
            val proc = ProcessBuilder("sh", "-c", command)
                .redirectErrorStream(true)
                .start()
            val out = ByteArrayOutputStream()
            val reader = Thread {
                runCatching { proc.inputStream.use { it.copyTo(out) } }
            }
            reader.start()
            val finished = proc.waitFor(timeoutSec.toLong(), TimeUnit.SECONDS)
            if (!finished) {
                proc.destroyForcibly()
                reader.join(500)
                return Pair(-1, out.toString("UTF-8") + "\n[timed out]")
            }
            reader.join(1000)
            Pair(proc.exitValue(), out.toString("UTF-8"))
        } catch (e: Exception) {
            Pair(-1, "shell error: ${e.message}")
        }
    }
}
