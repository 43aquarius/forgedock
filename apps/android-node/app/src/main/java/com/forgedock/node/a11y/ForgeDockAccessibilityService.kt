package com.forgedock.node.a11y

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Bitmap
import android.graphics.Path
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.view.Display
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

class ForgeDockAccessibilityService : AccessibilityService() {

    data class CachedRef(val bounds: Rect, val text: String, val className: String)

    companion object {
        @Volatile
        var instance: ForgeDockAccessibilityService? = null
            private set

        private val refCache = ConcurrentHashMap<String, CachedRef>()
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Pull-based snapshot model for minimal battery overhead.
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    fun captureSnapshot(screenW: Int, screenH: Int, maxDepth: Int, interactiveOnly: Boolean): JSONObject {
        val root = rootInActiveWindow
        val snapId = "s" + UUID.randomUUID().toString().replace("-", "").take(6)
        refCache.clear()

        val counter = AtomicInteger(0)
        val hashBuilder = StringBuilder()

        fun walk(node: AccessibilityNodeInfo?, depth: Int): JSONObject? {
            if (node == null || depth > maxDepth || counter.get() >= 250) return null
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val text = node.text?.toString()?.trim().orEmpty()
            val desc = node.contentDescription?.toString()?.trim().orEmpty()
            val viewId = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
            val cls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
            val clickable = node.isClickable || node.isLongClickable || node.isEditable || node.isCheckable

            val childrenArr = JSONArray()
            for (i in 0 until node.childCount) {
                val child = node.getChild(i) ?: continue
                val childObj = walk(child, depth + 1)
                if (childObj != null) childrenArr.put(childObj)
            }

            val hasContent = text.isNotEmpty() || desc.isNotEmpty() || viewId.isNotEmpty() || clickable
            if (interactiveOnly && !clickable && text.isEmpty() && desc.isEmpty() && childrenArr.length() == 0) {
                return null
            }
            if (!hasContent && childrenArr.length() == 0) return null

            val idx = counter.incrementAndGet()
            val refId = "@$snapId:e$idx"
            refCache[refId] = CachedRef(rect, text.ifEmpty { desc }, cls)

            val nx = ((rect.centerX().toFloat() / screenW.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
            val ny = ((rect.centerY().toFloat() / screenH.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
            hashBuilder.append(cls).append('|').append(text).append('|').append(desc).append('|').append(nx).append(',').append(ny).append(';')

            return JSONObject().apply {
                put("ref_id", refId)
                put("role", cls)
                if (text.isNotEmpty()) put("name", text)
                if (desc.isNotEmpty()) put("description", desc)
                if (viewId.isNotEmpty()) put("native_id", viewId)
                put("clickable", clickable)
                put("editable", node.isEditable)
                put("center_1000", JSONArray().put(nx).put(ny))
                if (childrenArr.length() > 0) put("children", childrenArr)
            }
        }

        val tree = walk(root, 0)
        val count = counter.get()
        val status = when {
            count == 0 -> "empty"
            count < 4 -> "thin"
            else -> "rich"
        }
        val frameHash = sha256Short(hashBuilder.toString())

        return JSONObject().apply {
            put("snapshot_id", snapId)
            put("package", root?.packageName?.toString() ?: "unknown")
            put("tree_status", status)
            put("element_count", count)
            put("frame_hash", frameHash)
            put("coord_space", "0..1000")
            put("tree", tree ?: JSONObject.NULL)
        }
    }

    fun getCachedRef(refId: String): CachedRef? = refCache[refId]

    fun clickAtPixel(x: Float, y: Float, count: Int = 1): Boolean {
        val taps = count.coerceIn(1, 3)
        for (i in 0 until taps) {
            val path = Path().apply { moveTo(x, y) }
            val stroke = GestureDescription.StrokeDescription(path, 0L, 45L)
            val gesture = GestureDescription.Builder().addStroke(stroke).build()
            if (!dispatchGestureBlocking(gesture)) return false
            if (i + 1 < taps) Thread.sleep(70)
        }
        return true
    }

    fun swipePixel(x1: Float, y1: Float, x2: Float, y2: Float, durationMs: Int): Boolean {
        val path = Path().apply {
            moveTo(x1, y1)
            lineTo(x2, y2)
        }
        val stroke = GestureDescription.StrokeDescription(path, 0L, durationMs.coerceIn(60, 4000).toLong())
        val gesture = GestureDescription.Builder().addStroke(stroke).build()
        return dispatchGestureBlocking(gesture)
    }

    fun setTextOnFocusedOrRef(refId: String?, text: String): Boolean {
        val target = if (!refId.isNullOrBlank()) {
            val rect = refCache[refId]?.bounds
            if (rect != null) findNodeByBounds(rootInActiveWindow, rect) else null
        } else {
            rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        } ?: return false

        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        return target.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
    }

    fun takeScreenshotJpeg(maxEdge: Int, quality: Int): Triple<ByteArray, Int, Int>? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val latch = CountDownLatch(1)
        var bitmap: Bitmap? = null

        takeScreenshot(
            Display.DEFAULT_DISPLAY,
            mainExecutor,
            object : TakeScreenshotCallback {
                override fun onSuccess(result: ScreenshotResult) {
                    runCatching {
                        val hw = Bitmap.wrapHardwareBuffer(result.hardwareBuffer, result.colorSpace)
                        bitmap = hw?.copy(Bitmap.Config.ARGB_8888, false)
                        hw?.recycle()
                        result.hardwareBuffer.close()
                    }
                    latch.countDown()
                }

                override fun onFailure(errorCode: Int) {
                    latch.countDown()
                }
            }
        )
        latch.await(5, TimeUnit.SECONDS)
        val bmp = bitmap ?: return null
        return try {
            compressBitmapToJpeg(bmp, maxEdge, quality)
        } finally {
            bmp.recycle()
        }
    }

    private fun dispatchGestureBlocking(gesture: GestureDescription): Boolean {
        val latch = CountDownLatch(1)
        var ok = false
        val dispatched = dispatchGesture(gesture, object : GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                ok = true
                latch.countDown()
            }

            override fun onCancelled(gestureDescription: GestureDescription?) {
                ok = false
                latch.countDown()
            }
        }, null)
        if (!dispatched) return false
        latch.await(5, TimeUnit.SECONDS)
        return ok
    }

    private fun findNodeByBounds(node: AccessibilityNodeInfo?, target: Rect): AccessibilityNodeInfo? {
        if (node == null) return null
        val r = Rect()
        node.getBoundsInScreen(r)
        if (r == target && node.isEditable) return node
        for (i in 0 until node.childCount) {
            val found = findNodeByBounds(node.getChild(i), target)
            if (found != null) return found
        }
        return if (r == target) node else null
    }

    private fun sha256Short(text: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(text.toByteArray())
        return digest.take(8).joinToString("") { "%02x".format(it) }
    }
}

fun compressBitmapToJpeg(bmp: Bitmap, maxEdge: Int, quality: Int): Triple<ByteArray, Int, Int> {
    val origW = bmp.width
    val origH = bmp.height
    val longEdge = maxOf(origW, origH)
    val capped = maxEdge.coerceIn(320, 4096)
    val scaled = if (longEdge > capped && longEdge > 0) {
        val ratio = capped.toFloat() / longEdge.toFloat()
        val nw = (origW * ratio).toInt().coerceAtLeast(1)
        val nh = (origH * ratio).toInt().coerceAtLeast(1)
        Bitmap.createScaledBitmap(bmp, nw, nh, true)
    } else {
        bmp
    }
    val out = ByteArrayOutputStream()
    scaled.compress(Bitmap.CompressFormat.JPEG, quality.coerceIn(30, 95), out)
    val w = scaled.width
    val h = scaled.height
    if (scaled !== bmp) scaled.recycle()
    return Triple(out.toByteArray(), w, h)
}
