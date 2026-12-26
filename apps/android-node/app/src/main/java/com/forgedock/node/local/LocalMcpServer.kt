package com.forgedock.node.local

import android.content.Context
import com.forgedock.node.BuildConfig
import com.forgedock.node.NodeConfig
import com.forgedock.node.exec.AndroidToolExecutor
import com.forgedock.node.mesh.MeshClientService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder

class LocalMcpServer(private val context: Context) {

    private var serverSocket: ServerSocket? = null
    private var scope: CoroutineScope? = null
    private var acceptJob: Job? = null
    private val executor = AndroidToolExecutor(context.applicationContext)

    @Volatile
    var boundPort: Int = 8765
        private set

    @Volatile
    var allowLan: Boolean = false
        private set

    fun start(port: Int, allowLanAccess: Boolean): Boolean {
        stop()
        val bindHost = if (allowLanAccess) "0.0.0.0" else "127.0.0.1"
        val sock = runCatching {
            ServerSocket(port, 32, InetAddress.getByName(bindHost)).apply {
                reuseAddress = true
            }
        }.getOrElse { e ->
            MeshClientService.appendLog("Local MCP bind failed ($bindHost:$port): ${e.message}")
            return false
        }
        serverSocket = sock
        boundPort = sock.localPort
        allowLan = allowLanAccess
        val s = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        scope = s
        acceptJob = s.launch {
            MeshClientService.appendLog("Local MCP listening on http://$bindHost:$boundPort/mcp")
            while (isActive && !sock.isClosed) {
                val client = runCatching { sock.accept() }.getOrNull() ?: break
                launch { handleClient(client) }
            }
        }
        return true
    }

    fun stop() {
        runCatching { acceptJob?.cancel() }
        acceptJob = null
        runCatching { serverSocket?.close() }
        serverSocket = null
        runCatching { scope?.cancel() }
        scope = null
    }

    private fun handleClient(socket: Socket) {
        socket.use { sock ->
            sock.soTimeout = 60_000
            val input = BufferedInputStream(sock.getInputStream())
            val output = sock.getOutputStream()

            val requestLine = readAsciiLine(input) ?: return
            val parts = requestLine.split(" ")
            if (parts.size < 2) return
            val method = parts[0].uppercase()
            val rawTarget = parts[1]
            val qIdx = rawTarget.indexOf('?')
            val path = if (qIdx >= 0) rawTarget.substring(0, qIdx) else rawTarget
            val query = if (qIdx >= 0) rawTarget.substring(qIdx + 1) else ""

            val headers = LinkedHashMap<String, String>()
            while (true) {
                val line = readAsciiLine(input) ?: break
                if (line.isEmpty()) break
                val colon = line.indexOf(':')
                if (colon > 0) {
                    headers[line.substring(0, colon).trim().lowercase()] =
                        line.substring(colon + 1).trim()
                }
            }

            if (method == "OPTIONS") {
                writeHttpResponse(output, 204, "No Content", "text/plain", ByteArray(0))
                return
            }

            val cfg = NodeConfig.load(context)
            if (method == "GET" && (path == "/health" || path == "/")) {
                val info = JSONObject().apply {
                    put("status", "ok")
                    put("mode", "standalone")
                    put("version", BuildConfig.VERSION_NAME)
                    put("node_id", cfg.nodeId)
                    put("mcp_path", "/mcp")
                    put("allow_lan", allowLan)
                    put("port", boundPort)
                }
                writeHttpResponse(output, 200, "OK", "application/json; charset=utf-8", info.toString().toByteArray(Charsets.UTF_8))
                return
            }

            if (!isAuthorized(headers, query, cfg.localMcpToken)) {
                val err = JSONObject().put("error", "Unauthorized: missing or invalid Bearer token")
                writeHttpResponse(output, 401, "Unauthorized", "application/json; charset=utf-8", err.toString().toByteArray(Charsets.UTF_8))
                return
            }

            if (method != "POST" || (path != "/mcp" && path != "/")) {
                val err = JSONObject().put("error", "Not found. POST JSON-RPC 2.0 requests to /mcp")
                writeHttpResponse(output, 404, "Not Found", "application/json; charset=utf-8", err.toString().toByteArray(Charsets.UTF_8))
                return
            }

            val contentLength = headers["content-length"]?.toIntOrNull()?.coerceIn(0, 8 * 1024 * 1024) ?: 0
            val bodyBytes = readExact(input, contentLength)
            val bodyText = String(bodyBytes, Charsets.UTF_8).trim()
            if (bodyText.isEmpty()) {
                writeHttpResponse(output, 400, "Bad Request", "application/json; charset=utf-8", """{"error":"Empty body"}""".toByteArray())
                return
            }

            val req = runCatching { JSONObject(bodyText) }.getOrElse {
                val resp = jsonRpcError(JSONObject.NULL, -32700, "Parse error")
                writeHttpResponse(output, 400, "Bad Request", "application/json; charset=utf-8", resp.toString().toByteArray(Charsets.UTF_8))
                return
            }

            val rpcMethod = req.optString("method", "")
            val hasId = req.has("id") && !req.isNull("id")
            val id: Any = if (hasId) req.get("id") else JSONObject.NULL

            if (!hasId || rpcMethod.startsWith("notifications/")) {
                writeHttpResponse(output, 202, "Accepted", "application/json; charset=utf-8", ByteArray(0))
                return
            }

            val responseJson = handleJsonRpc(id, rpcMethod, req.optJSONObject("params") ?: JSONObject())
            writeHttpResponse(
                output,
                200,
                "OK",
                "application/json; charset=utf-8",
                responseJson.toString().toByteArray(Charsets.UTF_8)
            )
        }
    }

    private fun handleJsonRpc(id: Any, method: String, params: JSONObject): JSONObject {
        return when (method) {
            "initialize" -> {
                val requestedProto = params.optString("protocolVersion", "2024-11-05")
                val result = JSONObject().apply {
                    put("protocolVersion", requestedProto.ifBlank { "2024-11-05" })
                    put("capabilities", JSONObject().put("tools", JSONObject()))
                    put("serverInfo", JSONObject().apply {
                        put("name", "praxlink-local")
                        put("version", BuildConfig.VERSION_NAME)
                    })
                }
                jsonRpcResult(id, result)
            }
            "ping" -> jsonRpcResult(id, JSONObject())
            "tools/list" -> jsonRpcResult(id, JSONObject().put("tools", buildToolList()))
            "tools/call" -> {
                val toolName = params.optString("name", "").trim()
                val args = params.optJSONObject("arguments") ?: JSONObject()
                if (toolName.isEmpty()) {
                    return jsonRpcError(id, -32602, "Missing tool name")
                }
                MeshClientService.appendLog("Local MCP -> $toolName")
                try {
                    val raw = executor.execute(toolName, args)
                    val content = formatToolResultContent(raw)
                    jsonRpcResult(id, JSONObject().apply {
                        put("content", content)
                        put("isError", false)
                    })
                } catch (e: Throwable) {
                    val msg = e.message ?: e.javaClass.simpleName
                    MeshClientService.appendLog("Local MCP ERR $toolName: $msg")
                    jsonRpcResult(id, JSONObject().apply {
                        put("content", JSONArray().put(JSONObject().apply {
                            put("type", "text")
                            put("text", "Error: $msg")
                        }))
                        put("isError", true)
                    })
                }
            }
            else -> jsonRpcError(id, -32601, "Method not found: $method")
        }
    }

    private fun formatToolResultContent(raw: String): JSONArray {
        val arr = JSONArray()
        val parsed = runCatching { JSONObject(raw) }.getOrNull()
        if (parsed != null && parsed.has("base64")) {
            val b64 = parsed.optString("base64", "")
            if (b64.isNotBlank()) {
                arr.put(JSONObject().apply {
                    put("type", "image")
                    put("data", b64)
                    put("mimeType", "image/jpeg")
                })
                val meta = JSONObject(parsed.toString())
                meta.remove("base64")
                arr.put(JSONObject().apply {
                    put("type", "text")
                    put("text", meta.toString())
                })
                return arr
            }
        }
        arr.put(JSONObject().apply {
            put("type", "text")
            put("text", raw)
        })
        return arr
    }

    private fun isAuthorized(headers: Map<String, String>, query: String, expectedToken: String): Boolean {
        if (expectedToken.isBlank()) return true
        val auth = headers["authorization"] ?: ""
        if (auth.startsWith("Bearer ", ignoreCase = true) && auth.substring(7).trim() == expectedToken) {
            return true
        }
        if (headers["x-praxlink-token"] == expectedToken || headers["x-forgedock-token"] == expectedToken) return true
        for (pair in query.split('&')) {
            val eq = pair.indexOf('=')
            if (eq > 0 && pair.substring(0, eq) == "token") {
                val decoded = runCatching { URLDecoder.decode(pair.substring(eq + 1), "UTF-8") }.getOrDefault("")
                if (decoded == expectedToken) return true
            }
        }
        return false
    }

    private fun jsonRpcResult(id: Any, result: JSONObject): JSONObject = JSONObject().apply {
        put("jsonrpc", "2.0")
        put("id", id)
        put("result", result)
    }

    private fun jsonRpcError(id: Any, code: Int, message: String): JSONObject = JSONObject().apply {
        put("jsonrpc", "2.0")
        put("id", id)
        put("error", JSONObject().apply {
            put("code", code)
            put("message", message)
        })
    }

    private fun writeHttpResponse(
        out: java.io.OutputStream,
        status: Int,
        reason: String,
        contentType: String,
        body: ByteArray
    ) {
        val sb = StringBuilder()
        sb.append("HTTP/1.1 ").append(status).append(' ').append(reason).append("\r\n")
        sb.append("Content-Type: ").append(contentType).append("\r\n")
        sb.append("Content-Length: ").append(body.size).append("\r\n")
        sb.append("Access-Control-Allow-Origin: *\r\n")
        sb.append("Access-Control-Allow-Headers: Authorization, Content-Type, X-PraxLink-Token, Mcp-Session-Id\r\n")
        sb.append("Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n")
        sb.append("Connection: close\r\n\r\n")
        out.write(sb.toString().toByteArray(Charsets.US_ASCII))
        if (body.isNotEmpty()) out.write(body)
        out.flush()
    }

    private fun readAsciiLine(input: InputStream): String? {
        val buf = ByteArrayOutputStream()
        var prev = -1
        while (true) {
            val b = input.read()
            if (b == -1) return if (buf.size() == 0) null else buf.toString("ISO-8859-1")
            if (b == '\n'.code) {
                val bytes = buf.toByteArray()
                val len = if (bytes.isNotEmpty() && prev == '\r'.code) bytes.size - 1 else bytes.size
                return String(bytes, 0, len, Charsets.ISO_8859_1)
            }
            buf.write(b)
            prev = b
        }
    }

    private fun readExact(input: InputStream, length: Int): ByteArray {
        if (length <= 0) return ByteArray(0)
        val out = ByteArray(length)
        var offset = 0
        while (offset < length) {
            val n = input.read(out, offset, length - offset)
            if (n <= 0) break
            offset += n
        }
        return if (offset == length) out else out.copyOf(offset)
    }

    private fun toolDef(name: String, desc: String, props: JSONObject = JSONObject(), required: List<String> = emptyList()): JSONObject {
        val schema = JSONObject().apply {
            put("type", "object")
            put("properties", props)
            if (required.isNotEmpty()) put("required", JSONArray(required))
        }
        return JSONObject().apply {
            put("name", name)
            put("description", desc)
            put("inputSchema", schema)
        }
    }

    private fun prop(type: String, desc: String): JSONObject =
        JSONObject().put("type", type).put("description", desc)

    private fun buildToolList(): JSONArray = JSONArray().apply {
        put(toolDef("ops_sys_info", "Get device battery, memory, storage, thermal status, and active control engines."))
        put(toolDef("desktop_screenshot", "Capture screen as JPEG image (0..1000 normalized coordinates).", JSONObject().apply {
            put("max_edge", prop("integer", "Max image dimension in pixels (default 1280)"))
            put("jpeg_quality", prop("integer", "JPEG quality 20..95 (default 72)"))
            put("virtual_display", prop("boolean", "Capture virtual display if active"))
        }))
        put(toolDef("desktop_snapshot", "Capture accessibility UI hierarchy with element refs.", JSONObject().apply {
            put("compact", prop("boolean", "Compact interactive-only tree"))
            put("max_elements", prop("integer", "Max elements to return"))
            put("root_ref", prop("string", "Subtree ref drilldown (e.g. e5)"))
            put("virtual_display", prop("boolean", "Target virtual display"))
        }))
        put(toolDef("desktop_find", "Find UI elements by text, role, or near_text anchor.", JSONObject().apply {
            put("text", prop("string", "Substring match on text or contentDescription"))
            put("near_text", prop("string", "Anchor text in same row/container"))
            put("include_context", prop("boolean", "Include row_text and nearby_actions"))
            put("virtual_display", prop("boolean", "Target virtual display"))
        }))
        put(toolDef("desktop_wait_for", "Wait until text appears or disappears on screen.", JSONObject().apply {
            put("text", prop("string", "Text to wait for"))
            put("timeout_ms", prop("integer", "Timeout in ms (default 5000)"))
        }))
        put(toolDef("desktop_click", "Click a UI element by ref from desktop_snapshot/desktop_find.", JSONObject().apply {
            put("ref", prop("string", "Element ref such as e12"))
            put("settle_ms", prop("integer", "Optional settle wait ms"))
        }, listOf("ref")))
        put(toolDef("desktop_click_at", "Tap at normalized 0..1000 coordinates.", JSONObject().apply {
            put("x", prop("number", "X in 0..1000"))
            put("y", prop("number", "Y in 0..1000"))
            put("long_press", prop("boolean", "Perform long press"))
            put("virtual_display", prop("boolean", "Target virtual display"))
        }, listOf("x", "y")))
        put(toolDef("desktop_scroll_at", "Scroll at normalized 0..1000 coordinates.", JSONObject().apply {
            put("x", prop("number", "X in 0..1000"))
            put("y", prop("number", "Y in 0..1000"))
            put("direction", prop("string", "up | down | left | right"))
            put("distance", prop("number", "Scroll distance in 0..1000"))
        }))
        put(toolDef("desktop_drag", "Drag/swipe between two normalized 0..1000 points.", JSONObject().apply {
            put("x1", prop("number", "Start X")); put("y1", prop("number", "Start Y"))
            put("x2", prop("number", "End X")); put("y2", prop("number", "End Y"))
            put("duration_ms", prop("integer", "Swipe duration ms"))
        }, listOf("x1", "y1", "x2", "y2")))
        put(toolDef("desktop_type", "Type or paste text into focused field.", JSONObject().apply {
            put("text", prop("string", "Text to input"))
        }, listOf("text")))
        put(toolDef("desktop_press", "Press system key or combo (back, home, recents, enter, unlock).", JSONObject().apply {
            put("key", prop("string", "Key name"))
            put("combo", prop("string", "Combo such as unlock"))
        }))
        put(toolDef("desktop_batch", "Execute multi-step UI action sequence atomically.", JSONObject().apply {
            put("steps", JSONObject().put("type", "array").put("description", "List of action step objects"))
        }, listOf("steps")))
        put(toolDef("desktop_list_apps", "List installed user/launchable Android apps."))
        put(toolDef("desktop_focus_window", "Bring an app package to foreground.", JSONObject().apply {
            put("package", prop("string", "Android package name"))
        }))
        put(toolDef("desktop_close_app", "Force-stop an app package (requires Shizuku).", JSONObject().apply {
            put("package", prop("string", "Android package name"))
        }, listOf("package")))
        put(toolDef("pc_open", "Launch an Android app package or URI.", JSONObject().apply {
            put("target", prop("string", "Package name or URI"))
            put("virtual_display", prop("boolean", "Launch on virtual display"))
        }, listOf("target")))
        put(toolDef("pc_notify", "Show a local Android notification.", JSONObject().apply {
            put("title", prop("string", "Title")); put("body", prop("string", "Body"))
        }))
        put(toolDef("pc_clipboard", "Read or write device clipboard.", JSONObject().apply {
            put("action", prop("string", "get | set")); put("text", prop("string", "Text to copy"))
        }))
        put(toolDef("shell_exec", "Run a shell command via Shizuku (UID 2000).", JSONObject().apply {
            put("command", prop("string", "Shell command"))
            put("timeout_sec", prop("integer", "Timeout seconds"))
        }, listOf("command")))
    }

    companion object {
        fun detectEndpoints(port: Int, allowLan: Boolean): List<Pair<String, String>> {
            val out = ArrayList<Pair<String, String>>()
            out.add("Local / Termux" to "http://127.0.0.1:$port/mcp")
            if (!allowLan) return out

            var tailscaleIp: String? = null
            var lanIp: String? = null
            runCatching {
                val ifaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
                while (ifaces.hasMoreElements()) {
                    val nif = ifaces.nextElement()
                    if (!nif.isUp || nif.isLoopback) continue
                    val addrs = nif.inetAddresses
                    while (addrs.hasMoreElements()) {
                        val addr = addrs.nextElement()
                        if (addr !is Inet4Address || addr.isLoopbackAddress) continue
                        val ip = addr.hostAddress ?: continue
                        if (isTailscaleCgnat(addr)) {
                            if (tailscaleIp == null) tailscaleIp = ip
                        } else if (addr.isSiteLocalAddress) {
                            if (lanIp == null) lanIp = ip
                        }
                    }
                }
            }
            tailscaleIp?.let { out.add("Tailscale" to "http://$it:$port/mcp") }
            lanIp?.let { out.add("LAN" to "http://$it:$port/mcp") }
            return out
        }

        private fun isTailscaleCgnat(addr: Inet4Address): Boolean {
            val b = addr.address
            val first = b[0].toInt() and 0xFF
            val second = b[1].toInt() and 0xFF
            return first == 100 && second in 64..127
        }
    }
}
