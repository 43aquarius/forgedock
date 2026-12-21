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
import kotlin.math.max
import kotlin.system.exitProcess

/**
 * Privileged Shizuku UserService running as UID 2000 (`shell`).
 * Injects hardware-level MotionEvents/KeyEvents via InputManager reflection (5-15ms, no fork)
 * so target apps see normal touchscreen/ADB events even when AccessibilityService is completely OFF.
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

    private fun injectEvent(event: InputEvent): Boolean {
        val im = inputManager ?: return false
        val method = injectMethod ?: return false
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
            val injected = injectEvent(down) && injectEvent(up)
            down.recycle()
            up.recycle()
            if (!injected) {
                ok = runShell("input tap ${x.toInt()} ${y.toInt()}", 5).first == 0
            }
            if (i + 1 < taps) Thread.sleep(60)
        }
        return ok
    }

    override fun injectSwipe(x1: Float, y1: Float, x2: Float, y2: Float, durationMs: Int): Boolean {
        val dur = durationMs.coerceIn(50, 4000)
        val steps = max(6, dur / 16)
        val downTime = SystemClock.uptimeMillis()

        val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, x1, y1, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val firstOk = injectEvent(down)
        down.recycle()
        if (!firstOk) {
            return runShell("input swipe ${x1.toInt()} ${y1.toInt()} ${x2.toInt()} ${y2.toInt()} $dur", 8).first == 0
        }

        val stepDelay = (dur.toLong() / steps).coerceAtLeast(8L)
        for (i in 1..steps) {
            val t = i.toFloat() / steps.toFloat()
            val cx = x1 + (x2 - x1) * t
            val cy = y1 + (y2 - y1) * t
            val now = SystemClock.uptimeMillis()
            val move = MotionEvent.obtain(downTime, now, MotionEvent.ACTION_MOVE, cx, cy, 0).apply {
                source = InputDevice.SOURCE_TOUCHSCREEN
            }
            injectEvent(move)
            move.recycle()
            Thread.sleep(stepDelay)
        }

        val up = MotionEvent.obtain(downTime, SystemClock.uptimeMillis(), MotionEvent.ACTION_UP, x2, y2, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
        }
        val upOk = injectEvent(up)
        up.recycle()
        return upOk
    }

    override fun injectKeyEvent(keyCode: Int): Boolean {
        val now = SystemClock.uptimeMillis()
        val down = KeyEvent(
            now, now, KeyEvent.ACTION_DOWN, keyCode, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD
        )
        val up = KeyEvent(
            now, now + 15L, KeyEvent.ACTION_UP, keyCode, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD
        )
        if (injectEvent(down) && injectEvent(up)) {
            return true
        }
        return runShell("input keyevent $keyCode", 5).first == 0
    }

    override fun inputText(text: String): Boolean {
        val escaped = text
            .replace("\\", "\\\\")
            .replace("'", "'\\''")
        return runShell("input text '$escaped'", 8).first == 0
    }

    override fun takeScreenshotPng(): ByteArray {
        val proc = ProcessBuilder("screencap", "-p").start()
        val out = ByteArrayOutputStream()
        proc.inputStream.use { it.copyTo(out) }
        proc.waitFor(10, TimeUnit.SECONDS)
        return out.toByteArray()
    }

    override fun takeScreenshotJpeg(maxEdge: Int, quality: Int): ByteArray {
        val png = takeScreenshotPng()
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
