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
import kotlin.math.abs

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

    private fun isOutOfViewport(rect: Rect, screenW: Int, screenH: Int): Boolean {
        if (rect.width() <= 1 || rect.height() <= 1) return true
        if (rect.right <= 0 || rect.bottom <= 0) return true
        if (rect.left >= screenW || rect.top >= screenH) return true
        return false
    }

    private fun shouldJoinWithoutSpace(prev: String, cur: String): Boolean {
        if (prev.isEmpty() || cur.isEmpty()) return true
        val last = prev.last()
        val first = cur.first()
        if (last in "+-/(（¥￥" || first in "/)）%:,.") return true
        if (prev.length <= 2 && cur.length <= 4 && cur.all { it.isDigit() || it in "./%" }) return true
        return false
    }

    private fun isMergeableTextLeaf(obj: JSONObject): Boolean {
        if (obj.has("children")) return false
        if (obj.optBoolean("clickable", false) || obj.optBoolean("editable", false)) return false
        if (obj.optString("description", "").isNotEmpty() || obj.optString("native_id", "").isNotEmpty()) return false
        return obj.optString("name", "").isNotEmpty()
    }

    private fun compactChildren(children: MutableList<JSONObject>): JSONArray {
        val merged = mutableListOf<JSONObject>()
        for (child in children) {
            if (merged.isNotEmpty() && isMergeableTextLeaf(merged.last()) && isMergeableTextLeaf(child)) {
                val prev = merged.last()
                val prevCenter = prev.optJSONArray("center_1000")
                val curCenter = child.optJSONArray("center_1000")
                val sameLine = prevCenter != null && curCenter != null &&
                    abs(prevCenter.optInt(1, -999) - curCenter.optInt(1, 999)) <= 15
                if (sameLine) {
                    val prevName = prev.optString("name", "")
                    val curName = child.optString("name", "")
                    val sep = if (shouldJoinWithoutSpace(prevName, curName)) "" else " "
                    prev.put("name", prevName + sep + curName)
                    continue
                }
            }
            merged.add(child)
        }
        val arr = JSONArray()
        for (item in merged) arr.put(item)
        return arr
    }

    fun captureSnapshot(
        screenW: Int,
        screenH: Int,
        maxDepth: Int,
        interactiveOnly: Boolean,
        compact: Boolean = true,
        rootRef: String? = null,
        previousFrame: String? = null,
        visibleOnly: Boolean = true
    ): JSONObject {
        val activeRoot = rootInActiveWindow
        val targetBounds = if (!rootRef.isNullOrBlank()) {
            refCache[rootRef]?.bounds
                ?: throw IllegalArgumentException("Unknown or stale root_ref: $rootRef")
        } else {
            null
        }
        val startNode = if (targetBounds != null) {
            findNodeByBounds(activeRoot, targetBounds)
                ?: throw IllegalArgumentException("Could not locate root_ref in active window: $rootRef")
        } else {
            activeRoot
        }

        val snapId = "s" + UUID.randomUUID().toString().replace("-", "").take(6)
        if (refCache.size > 1500) {
            refCache.clear()
        }

        val counter = AtomicInteger(0)
        val hashBuilder = StringBuilder()
        val maxRawDepth = (maxDepth + 24).coerceAtMost(48)

        fun walk(node: AccessibilityNodeInfo?, rawDepth: Int, semDepth: Int): JSONObject? {
            if (node == null || rawDepth > maxRawDepth || semDepth > maxDepth || counter.get() >= 250) return null
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val childCount = node.childCount

            if (visibleOnly && rawDepth > 0) {
                if (isOutOfViewport(rect, screenW, screenH)) return null
                if (childCount == 0 && !node.isVisibleToUser) return null
            }

            val text = node.text?.toString()?.trim().orEmpty()
            val desc = node.contentDescription?.toString()?.trim().orEmpty()
            val viewId = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
            val cls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
            val clickable = node.isClickable || node.isLongClickable || node.isEditable || node.isCheckable

            val hasOwnInfo = text.isNotEmpty() || desc.isNotEmpty() || viewId.isNotEmpty() || clickable
            val isPureSingleWrapper = compact && !hasOwnInfo && childCount == 1
            val nextSemDepth = if (isPureSingleWrapper) semDepth else semDepth + 1

            val childObjects = mutableListOf<JSONObject>()
            for (i in 0 until childCount) {
                val child = node.getChild(i) ?: continue
                val childObj = walk(child, rawDepth + 1, nextSemDepth)
                if (childObj != null) childObjects.add(childObj)
            }

            if (compact && !hasOwnInfo && childObjects.size == 1) {
                return childObjects[0]
            }

            if (interactiveOnly && !clickable && text.isEmpty() && desc.isEmpty() && childObjects.isEmpty()) {
                return null
            }
            if (!hasOwnInfo && childObjects.isEmpty()) return null

            val childrenArr = if (compact && childObjects.size > 1) {
                compactChildren(childObjects)
            } else {
                JSONArray().apply { childObjects.forEach { put(it) } }
            }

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

        val tree = walk(startNode, 0, 0)
        val count = counter.get()
        val status = when {
            count == 0 -> "empty"
            count < 4 -> "thin"
            else -> "rich"
        }
        val frameHash = sha256Short(hashBuilder.toString())

        if (!previousFrame.isNullOrBlank() && previousFrame == frameHash) {
            return JSONObject().apply {
                put("snapshot_id", snapId)
                put("package", activeRoot?.packageName?.toString() ?: "unknown")
                put("tree_status", status)
                put("element_count", count)
                put("frame_hash", frameHash)
                put("unchanged", true)
            }
        }

        return JSONObject().apply {
            put("snapshot_id", snapId)
            put("package", activeRoot?.packageName?.toString() ?: "unknown")
            put("tree_status", status)
            put("element_count", count)
            put("frame_hash", frameHash)
            put("coord_space", "0..1000")
            put("compact", compact)
            put("tree", tree ?: JSONObject.NULL)
        }
    }

    fun findElements(
        screenW: Int,
        screenH: Int,
        text: String? = null,
        name: String? = null,
        description: String? = null,
        role: String? = null,
        nativeId: String? = null,
        exact: Boolean = false,
        rootRef: String? = null,
        limit: Int = 20,
        first: Boolean = false,
        countOnly: Boolean = false,
        visibleOnly: Boolean = true
    ): JSONObject {
        val activeRoot = rootInActiveWindow
        val targetBounds = if (!rootRef.isNullOrBlank()) {
            refCache[rootRef]?.bounds
                ?: throw IllegalArgumentException("Unknown or stale root_ref: $rootRef")
        } else {
            null
        }
        val startNode = if (targetBounds != null) {
            findNodeByBounds(activeRoot, targetBounds)
                ?: throw IllegalArgumentException("Could not locate root_ref in active window: $rootRef")
        } else {
            activeRoot
        }

        val snapId = "f" + UUID.randomUUID().toString().replace("-", "").take(6)
        if (refCache.size > 1500) {
            refCache.clear()
        }

        val effectiveLimit = if (first) 1 else limit.coerceIn(1, 100)
        val matches = JSONArray()
        var totalMatches = 0
        val idxCounter = AtomicInteger(0)

        fun fieldMatches(candidate: String, query: String?): Boolean {
            if (query.isNullOrEmpty()) return true
            if (candidate.isEmpty()) return false
            return if (exact) {
                candidate.equals(query, ignoreCase = true)
            } else {
                candidate.contains(query, ignoreCase = true)
            }
        }

        fun walk(node: AccessibilityNodeInfo?, depth: Int) {
            if (node == null || depth > 48) return
            if (first && totalMatches >= 1) return
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val childCount = node.childCount

            if (visibleOnly && depth > 0) {
                if (isOutOfViewport(rect, screenW, screenH)) return
                if (childCount == 0 && !node.isVisibleToUser) return
            }

            val nodeText = node.text?.toString()?.trim().orEmpty()
            val nodeDesc = node.contentDescription?.toString()?.trim().orEmpty()
            val nodeViewId = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
            val nodeCls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
            val clickable = node.isClickable || node.isLongClickable || node.isEditable || node.isCheckable

            val hasQuery = !text.isNullOrEmpty() || !name.isNullOrEmpty() || !description.isNullOrEmpty() ||
                !role.isNullOrEmpty() || !nativeId.isNullOrEmpty()

            val textOk = if (text.isNullOrEmpty()) true else (fieldMatches(nodeText, text) || fieldMatches(nodeDesc, text))
            val nameOk = fieldMatches(nodeText, name)
            val descOk = fieldMatches(nodeDesc, description)
            val roleOk = fieldMatches(nodeCls, role)
            val idOk = fieldMatches(nodeViewId, nativeId)

            if (hasQuery && textOk && nameOk && descOk && roleOk && idOk) {
                totalMatches++
                if (!countOnly && matches.length() < effectiveLimit) {
                    val idx = idxCounter.incrementAndGet()
                    val refId = "@$snapId:e$idx"
                    refCache[refId] = CachedRef(rect, nodeText.ifEmpty { nodeDesc }, nodeCls)
                    val nx = ((rect.centerX().toFloat() / screenW.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    val ny = ((rect.centerY().toFloat() / screenH.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    val x1 = ((rect.left.toFloat() / screenW.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    val y1 = ((rect.top.toFloat() / screenH.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    val x2 = ((rect.right.toFloat() / screenW.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    val y2 = ((rect.bottom.toFloat() / screenH.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
                    matches.put(JSONObject().apply {
                        put("ref_id", refId)
                        put("role", nodeCls)
                        if (nodeText.isNotEmpty()) put("name", nodeText)
                        if (nodeDesc.isNotEmpty()) put("description", nodeDesc)
                        if (nodeViewId.isNotEmpty()) put("native_id", nodeViewId)
                        put("clickable", clickable)
                        put("editable", node.isEditable)
                        put("center_1000", JSONArray().put(nx).put(ny))
                        put("bounds_1000", JSONArray().put(x1).put(y1).put(x2).put(y2))
                    })
                }
            }

            for (i in 0 until childCount) {
                if (first && totalMatches >= 1) return
                walk(node.getChild(i), depth + 1)
            }
        }

        walk(startNode, 0)

        return JSONObject().apply {
            put("snapshot_id", snapId)
            put("package", activeRoot?.packageName?.toString() ?: "unknown")
            put("coord_space", "0..1000")
            put("total_matches", totalMatches)
            put("count", if (countOnly) totalMatches else matches.length())
            if (!countOnly) {
                put("matches", matches)
            }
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
