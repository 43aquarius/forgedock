package com.forgedock.node.a11y

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Bitmap
import android.graphics.Path
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.Display
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import com.forgedock.node.mesh.MeshClientService
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.abs

class ForgeDockAccessibilityService : AccessibilityService() {

    data class CachedRef(
        val bounds: Rect,
        val text: String,
        val className: String,
        val nativeId: String = "",
        val childCount: Int = 0,
        val path: List<Int> = emptyList(),
        val displayId: Int = 0
    )

    data class ResolvedTextTarget(
        val refId: String,
        val bounds: Rect,
        val centerNormX: Int,
        val centerNormY: Int,
        val label: String,
        val rowText: String,
        val displayId: Int = 0
    )

    data class HitTestInfo(
        val bounds: Rect,
        val selfText: String,
        val selfDesc: String,
        val rowText: String,
        val className: String,
        val nativeId: String,
        val clickable: Boolean,
        val editable: Boolean,
        val isPassword: Boolean,
        val inWebView: Boolean
    )

    data class PageSensitivity(
        val frameHash: String,
        val packageName: String,
        val matchedPageRule: String?,
        val hasFocusedPassword: Boolean
    )

    private data class FlatNode(
        val node: AccessibilityNodeInfo,
        val path: List<Int>,
        val rect: Rect,
        val text: String,
        val desc: String,
        val viewId: String,
        val cls: String,
        val clickable: Boolean,
        val parentClickable: Boolean,
        val editable: Boolean,
        val childCount: Int,
        val cx: Int,
        val cy: Int,
        val x1: Int,
        val y1: Int,
        val x2: Int,
        val y2: Int
    )

    companion object {
        @Volatile
        var instance: ForgeDockAccessibilityService? = null
            private set

        private val refCache = ConcurrentHashMap<String, CachedRef>()
        private val lastEventUptimeMs = AtomicLong(0L)
        private val COUNTDOWN_NOISE_REGEX = Regex("\\b\\d{1,3}\\s*(?:s|sec|秒)\\b", RegexOption.IGNORE_CASE)
        private val CLOCK_NOISE_REGEX = Regex("\\b\\d{1,2}:\\d{2}(?::\\d{2})?\\b")

        fun lastA11yEventUptimeMs(): Long = lastEventUptimeMs.get()
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        lastEventUptimeMs.set(SystemClock.uptimeMillis())
        MeshClientService.onA11yConnected()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Zero-traversal atomic timestamp for settleAfterAction.
        lastEventUptimeMs.set(SystemClock.uptimeMillis())
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        if (instance === this) {
            instance = null
            MeshClientService.onA11yDisconnected()
        }
        super.onDestroy()
    }

    fun rootForDisplay(displayId: Int = 0): AccessibilityNodeInfo? {
        if (displayId <= 0) return rootInActiveWindow
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val displayWindows = runCatching { windowsOnAllDisplays.get(displayId) }.getOrNull()
        if (displayWindows.isNullOrEmpty()) return null
        val appWindows = displayWindows
            .filter { it.type == AccessibilityWindowInfo.TYPE_APPLICATION }
            .sortedByDescending { it.layer }
        for (w in appWindows) {
            if (w.isActive) {
                w.root?.let { return it }
            }
        }
        for (w in appWindows) {
            w.root?.let { return it }
        }
        val otherWindows = displayWindows
            .filter { it.type != AccessibilityWindowInfo.TYPE_INPUT_METHOD }
            .sortedByDescending { it.layer }
        for (w in otherWindows) {
            w.root?.let { return it }
        }
        return null
    }

    private fun sanitizeTextForHash(raw: String, cls: String, isFocusedEditable: Boolean): String {
        if (raw.isEmpty()) return ""
        if (cls.contains("ProgressBar", ignoreCase = true) || cls.contains("SeekBar", ignoreCase = true)) {
            return ""
        }
        if (isFocusedEditable) return ""
        val noCountdown = COUNTDOWN_NOISE_REGEX.replace(raw, "")
        return CLOCK_NOISE_REGEX.replace(noCountdown, "").trim()
    }

    private fun isWebViewNode(node: AccessibilityNodeInfo?): Boolean {
        var cur = node
        var hops = 0
        while (cur != null && hops <= 10) {
            val c = cur.className?.toString().orEmpty()
            if (c.contains("WebView", ignoreCase = true)) return true
            cur = cur.parent
            hops++
        }
        return false
    }

    private fun isDegenerateBounds(rect: Rect): Boolean {
        return rect.width() <= 1 || rect.height() <= 1
    }

    private fun isStrictlyOutsideViewport(rect: Rect, screenW: Int, screenH: Int): Boolean {
        return rect.right <= 0 || rect.bottom <= 0 || rect.left >= screenW || rect.top >= screenH
    }

    private fun isOutOfViewport(rect: Rect, screenW: Int, screenH: Int): Boolean {
        if (isDegenerateBounds(rect)) return true
        return isStrictlyOutsideViewport(rect, screenW, screenH)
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
        visibleOnly: Boolean = true,
        displayId: Int = 0
    ): JSONObject {
        val cachedRoot = if (!rootRef.isNullOrBlank()) {
            refCache[rootRef]
                ?: throw IllegalArgumentException("Unknown or stale root_ref: $rootRef")
        } else {
            null
        }
        val effectiveDisplayId = cachedRoot?.displayId ?: displayId
        val activeRoot = rootForDisplay(effectiveDisplayId)
        val (startNode, startPath) = if (cachedRoot != null) {
            resolveCachedNodeWithPath(activeRoot, cachedRoot)
                ?: throw IllegalArgumentException("Could not locate root_ref in active window: $rootRef")
        } else {
            Pair(activeRoot, emptyList())
        }

        val snapId = "s" + UUID.randomUUID().toString().replace("-", "").take(6)
        if (refCache.size > 1500) {
            refCache.clear()
        }

        val counter = AtomicInteger(0)
        val hashBuilder = StringBuilder()
        val maxRawDepth = (maxDepth + 36).coerceAtMost(64)

        fun walk(node: AccessibilityNodeInfo?, rawDepth: Int, semDepth: Int, path: List<Int>): JSONObject? {
            if (node == null || rawDepth > maxRawDepth || semDepth > maxDepth || counter.get() >= 250) return null
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val childCount = node.childCount

            if (visibleOnly && rawDepth > 0) {
                if (childCount == 0) {
                    if (isOutOfViewport(rect, screenW, screenH) || !node.isVisibleToUser) return null
                } else {
                    if (!isDegenerateBounds(rect) && isStrictlyOutsideViewport(rect, screenW, screenH)) return null
                }
            }

            val text = node.text?.toString()?.trim().orEmpty()
            val desc = node.contentDescription?.toString()?.trim().orEmpty()
            val viewId = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
            val cls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
            val clickable = node.isClickable || node.isLongClickable || node.isEditable || node.isCheckable

            val hasOwnInfo = text.isNotEmpty() || desc.isNotEmpty() || viewId.isNotEmpty() || clickable
            val isPureSingleWrapper = compact && (!hasOwnInfo || isDegenerateBounds(rect)) && childCount == 1
            val nextSemDepth = if (isPureSingleWrapper) semDepth else semDepth + 1

            val childObjects = mutableListOf<JSONObject>()
            for (i in 0 until childCount) {
                val child = node.getChild(i) ?: continue
                val childObj = walk(child, rawDepth + 1, nextSemDepth, path + i)
                if (childObj != null) childObjects.add(childObj)
            }

            if (compact && !hasOwnInfo && childObjects.size == 1) {
                return childObjects[0]
            }
            if (visibleOnly && rawDepth > 0 && isDegenerateBounds(rect) && childObjects.isEmpty()) {
                return null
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
            refCache[refId] = CachedRef(rect, text.ifEmpty { desc }, cls, viewId, childCount, path, effectiveDisplayId)

            val nx = ((rect.centerX().toFloat() / screenW.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
            val ny = ((rect.centerY().toFloat() / screenH.coerceAtLeast(1)) * 1000f).toInt().coerceIn(0, 1000)
            val focusedEditable = node.isEditable && node.isFocused
            val hText = sanitizeTextForHash(text, cls, focusedEditable)
            val hDesc = sanitizeTextForHash(desc, cls, focusedEditable)
            val stateBits = (if (node.isChecked) 1 else 0) or (if (node.isSelected) 2 else 0)
            hashBuilder.append(cls).append('|').append(hText).append('|').append(hDesc)
                .append('|').append(stateBits).append('|').append(nx).append(',').append(ny).append(';')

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

        val tree = walk(startNode, 0, 0, startPath)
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
                put("display_id", effectiveDisplayId)
                put("tree_status", status)
                put("element_count", count)
                put("frame_hash", frameHash)
                put("unchanged", true)
            }
        }

        return JSONObject().apply {
            put("snapshot_id", snapId)
            put("package", activeRoot?.packageName?.toString() ?: "unknown")
            put("display_id", effectiveDisplayId)
            put("tree_status", status)
            put("element_count", count)
            put("frame_hash", frameHash)
            put("coord_space", "0..1000")
            put("compact", compact)
            put("tree", tree ?: JSONObject.NULL)
        }
    }

    private fun collectVisibleFlatNodes(
        startNode: AccessibilityNodeInfo?,
        startPath: List<Int>,
        screenW: Int,
        screenH: Int,
        visibleOnly: Boolean
    ): List<FlatNode> {
        val out = mutableListOf<FlatNode>()
        val wF = screenW.coerceAtLeast(1).toFloat()
        val hF = screenH.coerceAtLeast(1).toFloat()

        fun walk(node: AccessibilityNodeInfo?, depth: Int, path: List<Int>, parentClickable: Boolean) {
            if (node == null || depth > 64 || out.size >= 700) return
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val childCount = node.childCount

            if (visibleOnly && depth > 0) {
                if (childCount == 0) {
                    if (isOutOfViewport(rect, screenW, screenH) || !node.isVisibleToUser) return
                } else {
                    if (!isDegenerateBounds(rect) && isStrictlyOutsideViewport(rect, screenW, screenH)) return
                }
            }

            val nodeText = node.text?.toString()?.trim().orEmpty()
            val nodeDesc = node.contentDescription?.toString()?.trim().orEmpty()
            val nodeViewId = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
            val nodeCls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
            val clickable = node.isClickable || node.isLongClickable || node.isEditable || node.isCheckable

            if (!isDegenerateBounds(rect) && (nodeText.isNotEmpty() || nodeDesc.isNotEmpty() || clickable || nodeViewId.isNotEmpty())) {
                val cx = ((rect.centerX().toFloat() / wF) * 1000f).toInt().coerceIn(0, 1000)
                val cy = ((rect.centerY().toFloat() / hF) * 1000f).toInt().coerceIn(0, 1000)
                val x1 = ((rect.left.toFloat() / wF) * 1000f).toInt().coerceIn(0, 1000)
                val y1 = ((rect.top.toFloat() / hF) * 1000f).toInt().coerceIn(0, 1000)
                val x2 = ((rect.right.toFloat() / wF) * 1000f).toInt().coerceIn(0, 1000)
                val y2 = ((rect.bottom.toFloat() / hF) * 1000f).toInt().coerceIn(0, 1000)
                out.add(
                    FlatNode(
                        node = node,
                        path = path,
                        rect = Rect(rect),
                        text = nodeText,
                        desc = nodeDesc,
                        viewId = nodeViewId,
                        cls = nodeCls,
                        clickable = clickable,
                        parentClickable = parentClickable,
                        editable = node.isEditable,
                        childCount = childCount,
                        cx = cx,
                        cy = cy,
                        x1 = x1,
                        y1 = y1,
                        x2 = x2,
                        y2 = y2
                    )
                )
            }

            for (i in 0 until childCount) {
                if (out.size >= 700) return
                walk(node.getChild(i), depth + 1, path + i, clickable)
            }
        }

        walk(startNode, 0, startPath, false)
        return out
    }

    private fun hasPrefix(path: List<Int>, prefix: List<Int>): Boolean {
        if (prefix.isEmpty() || path.size < prefix.size) return false
        for (i in prefix.indices) {
            if (path[i] != prefix[i]) return false
        }
        return true
    }

    private fun findRowNodesFor(
        target: FlatNode,
        allNodes: List<FlatNode>,
        screenW: Int,
        screenH: Int
    ): Triple<AccessibilityNodeInfo?, List<Int>, List<FlatNode>> {
        val wF = screenW.coerceAtLeast(1).toFloat()
        val hF = screenH.coerceAtLeast(1).toFloat()
        var bestParent: AccessibilityNodeInfo? = null
        var bestParentPath: List<Int> = emptyList()
        var immediateParent: AccessibilityNodeInfo? = null
        var immediateParentPath: List<Int> = emptyList()

        var cur = target.node.parent
        var hops = 1
        while (cur != null && hops <= 5 && target.path.size >= hops) {
            val candPath = target.path.dropLast(hops)
            if (hops == 1) {
                immediateParent = cur
                immediateParentPath = candPath
            }
            val pr = Rect()
            cur.getBoundsInScreen(pr)
            if (!isDegenerateBounds(pr)) {
                val pw = ((pr.width().toFloat() / wF) * 1000f).toInt()
                val ph = ((pr.height().toFloat() / hF) * 1000f).toInt()
                if (ph in 28..240 && pw >= 380) {
                    val structural = allNodes.filter { hasPrefix(it.path, candPath) }
                    if (structural.size in 2..24) {
                        return Triple(cur, candPath, structural)
                    }
                    if (bestParent == null) {
                        bestParent = cur
                        bestParentPath = candPath
                    }
                }
            }
            cur = cur.parent
            hops++
        }

        // Geometric horizontal-band fallback for flat WebViews (e.g. Xianyu taskListWrap).
        val bandNodes = allNodes.filter { other ->
            val oh = other.y2 - other.y1
            oh <= 180 && (
                abs(other.cy - target.cy) <= 46 ||
                    (other.y1 <= target.y2 + 16 && other.y2 >= target.y1 - 16 && abs(other.cy - target.cy) <= 62)
                )
        }
        val parentNode = bestParent ?: immediateParent
        val parentPath = if (bestParent != null) bestParentPath else immediateParentPath
        return Triple(parentNode, parentPath, bandNodes)
    }

    private fun buildRowText(rowNodes: List<FlatNode>): String {
        val seen = LinkedHashSet<String>()
        val sorted = rowNodes.sortedWith(compareBy<FlatNode>({ it.y1 / 24 }, { it.x1 }))
        for (n in sorted) {
            val lbl = n.text.ifEmpty { n.desc }.trim()
            if (lbl.isNotEmpty() && lbl.length <= 80) {
                seen.add(lbl)
            }
        }
        val joined = seen.joinToString(" | ")
        return if (joined.length > 140) joined.take(137) + "..." else joined
    }

    private fun isRowActionCandidate(other: FlatNode, anchor: FlatNode): Boolean {
        if (other.path == anchor.path) return false
        if (other.clickable || other.parentClickable) return true
        val lbl = other.text.ifEmpty { other.desc }
        return lbl.length in 1..14 && (other.cx >= anchor.cx + 100 || other.x1 >= 580)
    }

    private fun buildNearbyActions(
        anchor: FlatNode,
        rowNodes: List<FlatNode>,
        snapId: String,
        idxCounter: AtomicInteger,
        displayId: Int = 0
    ): JSONArray {
        val candidates = rowNodes
            .filter { isRowActionCandidate(it, anchor) }
            .sortedWith(
                compareBy<FlatNode>(
                    { abs(it.cy - anchor.cy) },
                    { if (it.clickable || it.parentClickable) 0 else 1 },
                    { if (it.cx > anchor.cx) 0 else 1 },
                    { -it.cx }
                )
            )
        val arr = JSONArray()
        val dedup = HashSet<String>()
        for (cand in candidates) {
            if (arr.length() >= 4) break
            val lbl = cand.text.ifEmpty { cand.desc }
            val key = "${lbl}|${cand.cx / 24}|${cand.cy / 24}"
            if (!dedup.add(key)) continue
            val aRef = "@$snapId:a${idxCounter.incrementAndGet()}"
            refCache[aRef] = CachedRef(cand.rect, lbl, cand.cls, cand.viewId, cand.childCount, cand.path, displayId)
            arr.put(JSONObject().apply {
                put("ref_id", aRef)
                put("role", cand.cls)
                if (lbl.isNotEmpty()) put("name", lbl)
                put("clickable", cand.clickable || cand.parentClickable)
                put("center_1000", JSONArray().put(cand.cx).put(cand.cy))
            })
        }
        return arr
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
        visibleOnly: Boolean = true,
        includeContext: Boolean = true,
        nearText: String? = null,
        displayId: Int = 0
    ): JSONObject {
        val cachedRoot = if (!rootRef.isNullOrBlank()) {
            refCache[rootRef]
                ?: throw IllegalArgumentException("Unknown or stale root_ref: $rootRef")
        } else {
            null
        }
        val effectiveDisplayId = cachedRoot?.displayId ?: displayId
        val activeRoot = rootForDisplay(effectiveDisplayId)
        val (startNode, startPath) = if (cachedRoot != null) {
            resolveCachedNodeWithPath(activeRoot, cachedRoot)
                ?: throw IllegalArgumentException("Could not locate root_ref in active window: $rootRef")
        } else {
            Pair(activeRoot, emptyList())
        }

        val snapId = "f" + UUID.randomUUID().toString().replace("-", "").take(6)
        if (refCache.size > 1500) {
            refCache.clear()
        }

        val effectiveLimit = if (first) 1 else limit.coerceIn(1, 100)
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

        val hasMainQuery = !text.isNullOrEmpty() || !name.isNullOrEmpty() || !description.isNullOrEmpty() ||
            !role.isNullOrEmpty() || !nativeId.isNullOrEmpty()

        fun matchesMainFilter(n: FlatNode): Boolean {
            val textOk = if (text.isNullOrEmpty()) true else (fieldMatches(n.text, text) || fieldMatches(n.desc, text))
            val nameOk = fieldMatches(n.text, name)
            val descOk = fieldMatches(n.desc, description)
            val roleOk = fieldMatches(n.cls, role)
            val idOk = fieldMatches(n.viewId, nativeId)
            return textOk && nameOk && descOk && roleOk && idOk
        }

        val allNodes = collectVisibleFlatNodes(startNode, startPath, screenW, screenH, visibleOnly)
        val matchedPairs = mutableListOf<Pair<FlatNode, FlatNode?>>() // (matchNode, optionalAnchor)

        if (!nearText.isNullOrBlank()) {
            val anchors = allNodes.filter { n ->
                n.text.contains(nearText, ignoreCase = true) || n.desc.contains(nearText, ignoreCase = true)
            }
            val seenPaths = HashSet<List<Int>>()
            for (anchor in anchors) {
                val (_, _, rowNodes) = findRowNodesFor(anchor, allNodes, screenW, screenH)
                val cands = if (hasMainQuery) {
                    rowNodes.filter { matchesMainFilter(it) }
                } else {
                    rowNodes.filter { isRowActionCandidate(it, anchor) }
                }.sortedWith(
                    compareBy<FlatNode>(
                        { if (it.path == anchor.path) 1 else 0 },
                        { abs(it.cy - anchor.cy) },
                        { if (it.clickable || it.parentClickable) 0 else 1 },
                        { if (it.cx > anchor.cx) 0 else 1 },
                        { -it.cx }
                    )
                )
                for (c in cands) {
                    if (seenPaths.add(c.path)) {
                        matchedPairs.add(Pair(c, anchor))
                    }
                }
            }
        } else if (hasMainQuery) {
            for (n in allNodes) {
                if (matchesMainFilter(n)) {
                    matchedPairs.add(Pair(n, null))
                }
            }
        }

        val totalMatches = matchedPairs.size
        val matches = JSONArray()
        if (!countOnly) {
            for ((m, anchor) in matchedPairs.take(effectiveLimit)) {
                val idx = idxCounter.incrementAndGet()
                val refId = "@$snapId:e$idx"
                val lbl = m.text.ifEmpty { m.desc }
                refCache[refId] = CachedRef(m.rect, lbl, m.cls, m.viewId, m.childCount, m.path, effectiveDisplayId)

                val item = JSONObject().apply {
                    put("ref_id", refId)
                    put("role", m.cls)
                    if (m.text.isNotEmpty()) put("name", m.text)
                    if (m.desc.isNotEmpty()) put("description", m.desc)
                    if (m.viewId.isNotEmpty()) put("native_id", m.viewId)
                    put("clickable", m.clickable || m.parentClickable)
                    put("editable", m.editable)
                    put("center_1000", JSONArray().put(m.cx).put(m.cy))
                    put("bounds_1000", JSONArray().put(m.x1).put(m.y1).put(m.x2).put(m.y2))
                }

                if (includeContext) {
                    val contextTarget = anchor ?: m
                    val (parentNode, parentPath, rowNodes) = findRowNodesFor(contextTarget, allNodes, screenW, screenH)
                    if (parentNode != null) {
                        val pr = Rect()
                        parentNode.getBoundsInScreen(pr)
                        val pRef = "@$snapId:p${idxCounter.incrementAndGet()}"
                        val pCls = parentNode.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()
                        val pVid = parentNode.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
                        val pTxt = parentNode.text?.toString()?.trim().orEmpty()
                            .ifEmpty { parentNode.contentDescription?.toString()?.trim().orEmpty() }
                        refCache[pRef] = CachedRef(pr, pTxt, pCls, pVid, parentNode.childCount, parentPath, effectiveDisplayId)
                        item.put("parent_ref", pRef)
                    }
                    val rowText = buildRowText(rowNodes)
                    if (rowText.isNotEmpty()) item.put("row_text", rowText)
                    val nearby = buildNearbyActions(m, rowNodes, snapId, idxCounter, effectiveDisplayId)
                    if (nearby.length() > 0) item.put("nearby_actions", nearby)
                    if (anchor != null) {
                        val aTxt = anchor.text.ifEmpty { anchor.desc }
                        if (aTxt.isNotEmpty()) item.put("anchor_text", aTxt)
                    }
                }
                matches.put(item)
            }
        }

        return JSONObject().apply {
            put("snapshot_id", snapId)
            put("package", activeRoot?.packageName?.toString() ?: "unknown")
            put("display_id", effectiveDisplayId)
            put("coord_space", "0..1000")
            put("total_matches", totalMatches)
            put("count", if (countOnly) totalMatches else matches.length())
            if (!countOnly) {
                put("matches", matches)
            }
        }
    }

    fun resolveTextTarget(
        screenW: Int,
        screenH: Int,
        text: String? = null,
        nearText: String? = null,
        role: String? = null,
        nativeId: String? = null,
        exact: Boolean = false,
        rootRef: String? = null,
        nth: Int = 0,
        visibleOnly: Boolean = true,
        displayId: Int = 0
    ): ResolvedTextTarget? {
        val limit = (nth + 8).coerceIn(8, 50)
        val res = findElements(
            screenW = screenW,
            screenH = screenH,
            text = text,
            role = role,
            nativeId = nativeId,
            exact = exact,
            rootRef = rootRef,
            limit = limit,
            first = false,
            countOnly = false,
            visibleOnly = visibleOnly,
            includeContext = true,
            nearText = nearText,
            displayId = displayId
        )
        val arr = res.optJSONArray("matches") ?: return null
        if (arr.length() == 0) return null

        val chosen: JSONObject = if (nth > 0) {
            if (nth >= arr.length()) return null
            arr.getJSONObject(nth)
        } else if (!nearText.isNullOrBlank()) {
            // Already sorted by vertical proximity to anchor + clickability + right alignment.
            arr.getJSONObject(0)
        } else {
            var best = arr.getJSONObject(0)
            if (!best.optBoolean("clickable", false)) {
                for (i in 1 until arr.length()) {
                    val cand = arr.getJSONObject(i)
                    if (cand.optBoolean("clickable", false)) {
                        best = cand
                        break
                    }
                }
            }
            best
        }

        val refId = chosen.optString("ref_id", "")
        val cached = refCache[refId] ?: return null
        val center = chosen.optJSONArray("center_1000")
        val cx = center?.optInt(0, 500) ?: 500
        val cy = center?.optInt(1, 500) ?: 500
        val lbl = chosen.optString("name", "").ifEmpty { chosen.optString("description", "") }
        val rowText = chosen.optString("row_text", "")
        return ResolvedTextTarget(
            refId = refId,
            bounds = Rect(cached.bounds),
            centerNormX = cx,
            centerNormY = cy,
            label = lbl,
            rowText = rowText,
            displayId = cached.displayId
        )
    }

    fun getCachedRef(refId: String): CachedRef? = refCache[refId]

    fun computeStableFrameHash(screenW: Int, screenH: Int, displayId: Int = 0): String {
        return inspectPageSensitivity(screenW, screenH, null, displayId).frameHash
    }

    fun inspectPageSensitivity(
        screenW: Int,
        screenH: Int,
        pageRegex: Regex?,
        displayId: Int = 0
    ): PageSensitivity {
        val activeRoot = rootForDisplay(displayId)
        val pkg = activeRoot?.packageName?.toString() ?: "unknown"
        if (activeRoot == null) {
            return PageSensitivity("empty", pkg, null, false)
        }
        val hashBuilder = StringBuilder()
        var matchedRule: String? = null
        var hasFocusedPassword = false
        var count = 0
        val wF = screenW.coerceAtLeast(1).toFloat()
        val hF = screenH.coerceAtLeast(1).toFloat()

        fun walk(node: AccessibilityNodeInfo?, depth: Int) {
            if (node == null || depth > 48 || count >= 300) return
            val rect = Rect()
            node.getBoundsInScreen(rect)
            val childCount = node.childCount
            if (depth > 0) {
                if (childCount == 0) {
                    if (isOutOfViewport(rect, screenW, screenH) || !node.isVisibleToUser) return
                } else {
                    if (!isDegenerateBounds(rect) && isStrictlyOutsideViewport(rect, screenW, screenH)) return
                }
            }
            val text = node.text?.toString()?.trim().orEmpty()
            val desc = node.contentDescription?.toString()?.trim().orEmpty()
            val cls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()

            if (node.isPassword && (node.isFocused || node.isEditable)) {
                hasFocusedPassword = true
            }
            if (pageRegex != null && matchedRule == null) {
                if (text.isNotEmpty()) {
                    pageRegex.find(text)?.let { matchedRule = it.value }
                }
                if (matchedRule == null && desc.isNotEmpty()) {
                    pageRegex.find(desc)?.let { matchedRule = it.value }
                }
            }

            if (!isDegenerateBounds(rect) && (text.isNotEmpty() || desc.isNotEmpty() || node.isClickable || node.isCheckable || node.isSelected)) {
                count++
                val nx = ((rect.centerX().toFloat() / wF) * 1000f).toInt().coerceIn(0, 1000)
                val ny = ((rect.centerY().toFloat() / hF) * 1000f).toInt().coerceIn(0, 1000)
                val focusedEditable = node.isEditable && node.isFocused
                val hText = sanitizeTextForHash(text, cls, focusedEditable)
                val hDesc = sanitizeTextForHash(desc, cls, focusedEditable)
                val stateBits = (if (node.isChecked) 1 else 0) or (if (node.isSelected) 2 else 0)
                hashBuilder.append(cls).append('|').append(hText).append('|').append(hDesc)
                    .append('|').append(stateBits).append('|').append(nx).append(',').append(ny).append(';')
            }

            for (i in 0 until childCount) {
                if (count >= 300) return
                walk(node.getChild(i), depth + 1)
            }
        }

        walk(activeRoot, 0)
        val hash = if (hashBuilder.isEmpty()) "empty" else sha256Short(hashBuilder.toString())
        return PageSensitivity(hash, pkg, matchedRule, hasFocusedPassword)
    }

    fun hitTestNode(px: Float, py: Float, screenW: Int, screenH: Int, displayId: Int = 0): HitTestInfo? {
        val activeRoot = rootForDisplay(displayId) ?: return null
        val allNodes = collectVisibleFlatNodes(activeRoot, emptyList(), screenW, screenH, visibleOnly = true)
        if (allNodes.isEmpty()) return null
        val ix = px.toInt()
        val iy = py.toInt()
        val hits = allNodes.filter { it.rect.contains(ix, iy) }
        if (hits.isEmpty()) return null
        val best = hits.minWithOrNull(
            compareBy<FlatNode> { it.rect.width().toLong() * it.rect.height().toLong() }
                .thenByDescending { it.path.size }
        ) ?: return null
        val (_, _, rowNodes) = findRowNodesFor(best, allNodes, screenW, screenH)
        val rowText = buildRowText(rowNodes)
        return HitTestInfo(
            bounds = Rect(best.rect),
            selfText = best.text,
            selfDesc = best.desc,
            rowText = rowText,
            className = best.cls,
            nativeId = best.viewId,
            clickable = best.clickable,
            editable = best.editable,
            isPassword = best.node.isPassword,
            inWebView = isWebViewNode(best.node)
        )
    }

    fun inspectRef(refId: String, screenW: Int, screenH: Int): HitTestInfo? {
        val cached = refCache[refId] ?: return null
        val activeRoot = rootForDisplay(cached.displayId) ?: return null
        val resolved = resolveCachedNodeWithPath(activeRoot, cached, requireEditable = false)
        val node = resolved?.first
        val rect = Rect()
        if (node != null) {
            node.getBoundsInScreen(rect)
        } else {
            rect.set(cached.bounds)
        }
        val selfText = node?.text?.toString()?.trim().orEmpty().ifEmpty { cached.text }
        val selfDesc = node?.contentDescription?.toString()?.trim().orEmpty()
        val cls = node?.className?.toString()?.substringAfterLast(".")?.trim().orEmpty().ifEmpty { cached.className }
        val vid = node?.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty().ifEmpty { cached.nativeId }
        val clickable = node?.let { it.isClickable || it.isLongClickable || it.isEditable || it.isCheckable } ?: true
        val editable = node?.isEditable ?: false
        val isPassword = node?.isPassword ?: false
        val inWebView = isWebViewNode(node)
        val hit = hitTestNode(rect.centerX().toFloat(), rect.centerY().toFloat(), screenW, screenH, cached.displayId)
        val rowText = hit?.rowText.orEmpty()
        return HitTestInfo(
            bounds = rect,
            selfText = selfText,
            selfDesc = selfDesc,
            rowText = rowText,
            className = cls,
            nativeId = vid,
            clickable = clickable,
            editable = editable,
            isPassword = isPassword,
            inWebView = inWebView
        )
    }

    fun performActionClickRef(refId: String): Boolean {
        val cached = refCache[refId] ?: return false
        val activeRoot = rootForDisplay(cached.displayId) ?: return false
        val node = resolveCachedNodeWithPath(activeRoot, cached, requireEditable = false)?.first ?: return false
        if (isWebViewNode(node)) return false
        if (!node.isClickable) return false
        return node.performAction(AccessibilityNodeInfo.ACTION_CLICK)
    }

    fun isFocusedNodePassword(displayId: Int = 0): Boolean {
        val focused = rootForDisplay(displayId)?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return false
        return focused.isPassword
    }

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

    fun setTextOnFocusedOrRef(refId: String?, text: String, displayId: Int = 0): Boolean {
        val target = if (!refId.isNullOrBlank()) {
            val cached = refCache[refId]
            if (cached != null) {
                val root = rootForDisplay(cached.displayId)
                resolveCachedNodeWithPath(root, cached, requireEditable = true)?.first
                    ?: resolveCachedNodeWithPath(root, cached, requireEditable = false)?.first
            } else {
                null
            }
        } else {
            rootForDisplay(displayId)?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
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

    private fun scoreNodeMatch(node: AccessibilityNodeInfo, cached: CachedRef, requireEditable: Boolean): Int {
        if (requireEditable && !node.isEditable) return -1000
        val r = Rect()
        node.getBoundsInScreen(r)
        val t = node.text?.toString()?.trim().orEmpty()
        val d = node.contentDescription?.toString()?.trim().orEmpty()
        val vid = node.viewIdResourceName?.substringAfterLast("/")?.trim().orEmpty()
        val cls = node.className?.toString()?.substringAfterLast(".")?.trim().orEmpty()

        var score = 0
        if (r == cached.bounds) {
            score += 45
        } else if (
            !isDegenerateBounds(r) && !isDegenerateBounds(cached.bounds) &&
            abs(r.centerX() - cached.bounds.centerX()) <= 28 &&
            abs(r.centerY() - cached.bounds.centerY()) <= 28 &&
            abs(r.width() - cached.bounds.width()) <= 48 &&
            abs(r.height() - cached.bounds.height()) <= 48
        ) {
            score += 22
        }

        if (cached.nativeId.isNotEmpty()) {
            score += if (vid == cached.nativeId) 40 else -20
        }
        if (cached.className.isNotEmpty() && cls == cached.className) {
            score += 18
        }
        if (cached.text.isNotEmpty()) {
            if (t == cached.text || d == cached.text) {
                score += 30
            } else if (t.contains(cached.text, ignoreCase = true) || d.contains(cached.text, ignoreCase = true)) {
                score += 12
            }
        }
        if (cached.childCount > 0) {
            score += when {
                node.childCount == 0 -> -90
                node.childCount == cached.childCount -> 22
                else -> 10
            }
        } else if (node.childCount == 0) {
            score += 8
        }
        if (requireEditable && node.isEditable) {
            score += 25
        }
        return score
    }

    private fun resolveCachedNodeWithPath(
        root: AccessibilityNodeInfo?,
        cached: CachedRef,
        requireEditable: Boolean = false
    ): Pair<AccessibilityNodeInfo, List<Int>>? {
        if (root == null) return null

        // 1. Fast path: follow exact recorded child-index path if structure is intact.
        if (cached.path.isNotEmpty()) {
            var cur: AccessibilityNodeInfo? = root
            for (idx in cached.path) {
                if (cur == null || idx < 0 || idx >= cur.childCount) {
                    cur = null
                    break
                }
                cur = cur.getChild(idx)
            }
            if (cur != null) {
                val fastScore = scoreNodeMatch(cur, cached, requireEditable)
                if (fastScore >= 45 && (cached.childCount == 0 || cur.childCount > 0)) {
                    return Pair(cur, cached.path)
                }
            }
        }

        // 2. Scored DFS fallback (strongly penalizes 0-child overlays sharing identical bounds).
        var bestNode: AccessibilityNodeInfo? = null
        var bestPath: List<Int> = emptyList()
        var bestScore = 24

        fun dfs(node: AccessibilityNodeInfo?, depth: Int, path: List<Int>) {
            if (node == null || depth > 64) return
            val s = scoreNodeMatch(node, cached, requireEditable)
            if (s > bestScore || (s == bestScore && cached.childCount > 0 && node.childCount > (bestNode?.childCount ?: -1))) {
                bestScore = s
                bestNode = node
                bestPath = path
            }
            val cc = node.childCount
            for (i in 0 until cc) {
                dfs(node.getChild(i), depth + 1, path + i)
            }
        }

        dfs(root, 0, emptyList())
        return bestNode?.let { Pair(it, bestPath) }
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
