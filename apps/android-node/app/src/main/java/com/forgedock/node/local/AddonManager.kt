package com.forgedock.node.local

import android.content.Context
import com.forgedock.node.NodeConfig
import com.forgedock.node.mesh.MeshClientService
import com.forgedock.node.shizuku.ShizukuManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream

enum class AddonKind(
    val id: String,
    val displayName: String,
    val approxSizeLabel: String,
    val downloadUrl: String,
    val isTarGz: Boolean = false,
    val tarBinaryName: String? = null
) {
    CLOUDFLARED(
        id = "cloudflared",
        displayName = "Cloudflare Tunnel",
        approxSizeLabel = "~30 MB",
        downloadUrl = "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-arm64"
    ),
    NGROK(
        id = "ngrok",
        displayName = "ngrok",
        approxSizeLabel = "~25 MB",
        downloadUrl = "https://bin.equinox.io/c/bNyj1mQVY4c/ngrok-v3-stable-linux-arm64.tgz",
        isTarGz = true,
        tarBinaryName = "ngrok"
    ),
    TSBRIDGE(
        id = "tsbridge",
        displayName = "Tailscale Funnel",
        approxSizeLabel = "~18 MB",
        downloadUrl = "https://github.com/43aquarius/forgedock/releases/latest/download/tsbridge-android-arm64"
    )
}

sealed class AddonStatus {
    object NotInstalled : AddonStatus()
    data class Downloading(val percent: Int) : AddonStatus()
    object Installed : AddonStatus()
    object Starting : AddonStatus()
    data class Running(val publicUrl: String) : AddonStatus()
    data class AuthRequired(val loginUrl: String) : AddonStatus()
    data class Error(val message: String) : AddonStatus()
}

object AddonManager {
    private const val ADDON_DIR = "/data/local/tmp/forgedock-addons"

    private val http = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(120, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

    private val _statuses = MutableStateFlow(
        AddonKind.values().associateWith<AddonKind, AddonStatus> { AddonStatus.NotInstalled }
    )
    val statuses: StateFlow<Map<AddonKind, AddonStatus>> = _statuses

    private fun setStatus(kind: AddonKind, status: AddonStatus) {
        val next = _statuses.value.toMutableMap()
        next[kind] = status
        _statuses.value = next
    }

    private fun shellQuote(s: String): String = "'" + s.replace("'", "'\"'\"'") + "'"

    suspend fun refreshAll(context: Context) = withContext(Dispatchers.IO) {
        val sz = ShizukuManager.ensureBound(context) ?: return@withContext
        val out = runCatching {
            sz.execShell(
                "for n in cloudflared ngrok tsbridge; do " +
                    "bin=$ADDON_DIR/\$n; pidf=$ADDON_DIR/\$n.pid; " +
                    "if [ -x \"\$bin\" ]; then " +
                    "if [ -f \"\$pidf\" ] && kill -0 \$(cat \"\$pidf\" 2>/dev/null) 2>/dev/null; then echo \"\$n:RUNNING\"; " +
                    "else echo \"\$n:INSTALLED\"; fi; " +
                    "else echo \"\$n:MISSING\"; fi; done",
                5
            )
        }.getOrNull() ?: return@withContext

        for (kind in AddonKind.values()) {
            val cur = _statuses.value[kind]
            if (cur is AddonStatus.Downloading || cur is AddonStatus.Starting) continue
            when {
                out.contains("${kind.id}:RUNNING") -> {
                    if (cur !is AddonStatus.Running && cur !is AddonStatus.AuthRequired) {
                        val url = parsePublicUrl(context, kind) ?: "Active"
                        setStatus(kind, AddonStatus.Running(url))
                    }
                }
                out.contains("${kind.id}:INSTALLED") -> setStatus(kind, AddonStatus.Installed)
                else -> setStatus(kind, AddonStatus.NotInstalled)
            }
        }
    }

    suspend fun downloadAndInstall(context: Context, kind: AddonKind): Result<Unit> = withContext(Dispatchers.IO) {
        val sz = ShizukuManager.ensureBound(context)
            ?: return@withContext Result.failure(
                IllegalStateException("Shizuku is required to run on-demand tunnel binaries on Android 10+ (W^X). Local Termux and the official Tailscale app work without Shizuku.")
            )

        val stageDir = context.externalCacheDir ?: context.cacheDir
        val rawFile = File(stageDir, "${kind.id}.download")
        val binFile = File(stageDir, "${kind.id}.bin")

        try {
            setStatus(kind, AddonStatus.Downloading(0))
            MeshClientService.appendLog("Downloading ${kind.displayName}...")
            val req = Request.Builder()
                .url(kind.downloadUrl)
                .header("User-Agent", "ForgeDock-Android")
                .build()

            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) {
                    throw IllegalStateException("HTTP ${resp.code} downloading ${kind.displayName}")
                }
                val body = resp.body ?: throw IllegalStateException("Empty download body")
                val total = body.contentLength()
                var readTotal = 0L
                var lastPct = -1
                body.byteStream().use { input ->
                    FileOutputStream(rawFile).use { out ->
                        val buf = ByteArray(32 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            out.write(buf, 0, n)
                            readTotal += n
                            if (total > 0) {
                                val pct = ((readTotal * 100L) / total).toInt().coerceIn(0, 99)
                                if (pct != lastPct) {
                                    lastPct = pct
                                    setStatus(kind, AddonStatus.Downloading(pct))
                                }
                            }
                        }
                    }
                }
            }

            if (kind.isTarGz) {
                extractSingleBinaryFromTarGz(rawFile, kind.tarBinaryName ?: kind.id, binFile)
            } else {
                rawFile.copyTo(binFile, overwrite = true)
            }

            verifyElfBinary(binFile)
            setStatus(kind, AddonStatus.Downloading(100))

            val srcPath = binFile.absolutePath
            val dstPath = "$ADDON_DIR/${kind.id}"
            val cmd = "mkdir -p $ADDON_DIR && cp ${shellQuote(srcPath)} ${shellQuote(dstPath)} && chmod 755 ${shellQuote(dstPath)} && ls -l ${shellQuote(dstPath)}"
            val res = sz.execShell(cmd, 15)
            if (!res.contains(kind.id)) {
                throw IllegalStateException("Install to $dstPath failed: $res")
            }

            setStatus(kind, AddonStatus.Installed)
            MeshClientService.appendLog("Installed ${kind.displayName} (${binFile.length() / (1024 * 1024)} MB)")
            Result.success(Unit)
        } catch (e: Throwable) {
            val msg = e.message ?: e.javaClass.simpleName
            setStatus(kind, AddonStatus.Error(msg))
            MeshClientService.appendLog("Addon ${kind.id} install failed: $msg")
            Result.failure(e)
        } finally {
            runCatching { rawFile.delete() }
            runCatching { binFile.delete() }
        }
    }

    suspend fun startTunnel(context: Context, kind: AddonKind): Result<String> = withContext(Dispatchers.IO) {
        val sz = ShizukuManager.ensureBound(context)
            ?: return@withContext Result.failure(IllegalStateException("Shizuku is not active"))

        if (!StandaloneServerService.running.value) {
            StandaloneServerService.start(context)
            delay(500)
        }
        val cfg = NodeConfig.load(context)
        val port = cfg.localMcpPort
        val bin = "$ADDON_DIR/${kind.id}"
        val logFile = "$ADDON_DIR/${kind.id}.log"
        val pidFile = "$ADDON_DIR/${kind.id}.pid"

        stopTunnel(context, kind)
        setStatus(kind, AddonStatus.Starting)

        val launchCmd = when (kind) {
            AddonKind.CLOUDFLARED -> {
                val cfToken = cfg.cfTunnelToken.trim()
                if (cfToken.isNotEmpty()) {
                    "rm -f $logFile && nohup $bin tunnel --no-autoupdate run --token ${shellQuote(cfToken)} > $logFile 2>&1 < /dev/null & echo \$! > $pidFile"
                } else {
                    "rm -f $logFile && nohup $bin tunnel --no-autoupdate --url http://127.0.0.1:$port > $logFile 2>&1 < /dev/null & echo \$! > $pidFile"
                }
            }
            AddonKind.NGROK -> {
                val token = cfg.ngrokAuthToken.trim()
                if (token.isEmpty()) {
                    setStatus(kind, AddonStatus.Error("ngrok Authtoken required"))
                    return@withContext Result.failure(IllegalStateException("Please set ngrok Authtoken first"))
                }
                val domainArg = cfg.ngrokDomain.trim().takeIf { it.isNotEmpty() }
                    ?.let { " --domain=${shellQuote(it)}" } ?: ""
                val yml = "$ADDON_DIR/ngrok.yml"
                "printf 'version: \"2\"\\nauthtoken: %s\\n' ${shellQuote(token)} > $yml && chmod 600 $yml && " +
                    "rm -f $logFile && nohup $bin http$domainArg --config $yml --log $logFile $port > /dev/null 2>&1 < /dev/null & echo \$! > $pidFile"
            }
            AddonKind.TSBRIDGE -> {
                val authArg = cfg.tsAuthKey.trim().takeIf { it.isNotEmpty() }
                    ?.let { " --authkey ${shellQuote(it)}" } ?: ""
                val funnelArg = if (cfg.tsFunnelEnabled) " --funnel" else ""
                val stateDir = "$ADDON_DIR/tsbridge-state"
                "mkdir -p $stateDir && rm -f $logFile && " +
                    "nohup $bin --target http://127.0.0.1:$port --state $stateDir --hostname ${shellQuote(cfg.nodeId)}$funnelArg$authArg > $logFile 2>&1 < /dev/null & echo \$! > $pidFile"
            }
        }

        val startOut = runCatching { sz.execShell(launchCmd, 8) }.getOrElse { e ->
            setStatus(kind, AddonStatus.Error(e.message ?: "Launch failed"))
            return@withContext Result.failure(e)
        }
        MeshClientService.appendLog("Starting ${kind.displayName} tunnel...")

        val deadline = System.currentTimeMillis() + 18_000L
        while (System.currentTimeMillis() < deadline) {
            delay(800)
            val loginUrl = if (kind == AddonKind.TSBRIDGE) parseLoginUrl(context) else null
            if (loginUrl != null) {
                setStatus(kind, AddonStatus.AuthRequired(loginUrl))
                MeshClientService.appendLog("Tailscale login needed: $loginUrl")
                return@withContext Result.success(loginUrl)
            }
            val url = parsePublicUrl(context, kind)
            if (url != null) {
                val mcpUrl = if (url.startsWith("http")) "${url.trimEnd('/')}/mcp" else url
                setStatus(kind, AddonStatus.Running(mcpUrl))
                MeshClientService.appendLog("${kind.displayName} ready: $mcpUrl")
                return@withContext Result.success(mcpUrl)
            }
            val alive = runCatching {
                sz.execShell("[ -f $pidFile ] && kill -0 \$(cat $pidFile 2>/dev/null) 2>/dev/null && echo ALIVE || echo DEAD", 3)
            }.getOrDefault("")
            if (alive.contains("DEAD")) {
                val tail = runCatching { sz.execShell("tail -n 12 $logFile 2>/dev/null", 3) }.getOrDefault(startOut)
                val err = tail.trim().ifEmpty { "Process exited early" }
                setStatus(kind, AddonStatus.Error(err.take(180)))
                return@withContext Result.failure(IllegalStateException(err))
            }
        }

        setStatus(kind, AddonStatus.Running("Running (check log for URL)"))
        Result.success("Running")
    }

    suspend fun stopTunnel(context: Context, kind: AddonKind) = withContext(Dispatchers.IO) {
        val sz = ShizukuManager.ensureBound(context) ?: return@withContext
        val pidFile = "$ADDON_DIR/${kind.id}.pid"
        runCatching {
            sz.execShell(
                "if [ -f $pidFile ]; then kill \$(cat $pidFile 2>/dev/null) 2>/dev/null; rm -f $pidFile; fi",
                5
            )
        }
        val exists = runCatching {
            sz.execShell("[ -x $ADDON_DIR/${kind.id} ] && echo YES || echo NO", 3)
        }.getOrDefault("")
        setStatus(kind, if (exists.contains("YES")) AddonStatus.Installed else AddonStatus.NotInstalled)
        MeshClientService.appendLog("Stopped ${kind.displayName}")
    }

    suspend fun stopAllTunnels(context: Context) {
        for (kind in AddonKind.values()) {
            val st = _statuses.value[kind]
            if (st is AddonStatus.Running || st is AddonStatus.Starting || st is AddonStatus.AuthRequired) {
                stopTunnel(context, kind)
            }
        }
    }

    suspend fun uninstall(context: Context, kind: AddonKind) = withContext(Dispatchers.IO) {
        stopTunnel(context, kind)
        val sz = ShizukuManager.ensureBound(context) ?: return@withContext
        runCatching {
            sz.execShell("rm -rf $ADDON_DIR/${kind.id} $ADDON_DIR/${kind.id}.pid $ADDON_DIR/${kind.id}.log $ADDON_DIR/${kind.id}.yml $ADDON_DIR/${kind.id}-state", 5)
        }
        setStatus(kind, AddonStatus.NotInstalled)
        MeshClientService.appendLog("Deleted ${kind.displayName} addon")
    }

    private fun parsePublicUrl(context: Context, kind: AddonKind): String? {
        if (kind == AddonKind.NGROK) {
            runCatching {
                val req = Request.Builder().url("http://127.0.0.1:4040/api/tunnels").build()
                http.newCall(req).execute().use { resp ->
                    if (resp.isSuccessful) {
                        val json = JSONObject(resp.body?.string() ?: "{}")
                        val tunnels = json.optJSONArray("tunnels")
                        if (tunnels != null) {
                            for (i in 0 until tunnels.length()) {
                                val u = tunnels.getJSONObject(i).optString("public_url", "")
                                if (u.startsWith("https://")) return u
                            }
                        }
                    }
                }
            }
        }
        val sz = ShizukuManager.ensureBound(context) ?: return null
        val log = runCatching { sz.execShell("cat $ADDON_DIR/${kind.id}.log 2>/dev/null", 3) }.getOrNull() ?: return null
        return when (kind) {
            AddonKind.CLOUDFLARED -> {
                Regex("https://[a-zA-Z0-9-]+\\.trycloudflare\\.com").find(log)?.value
                    ?: if (log.contains("Registered tunnel connection")) "Named Tunnel Connected" else null
            }
            AddonKind.NGROK -> {
                Regex("https://[a-zA-Z0-9.-]+\\.ngrok[^\\s\"']+").find(log)?.value
            }
            AddonKind.TSBRIDGE -> {
                Regex("TSBRIDGE_URL=(https?://[^\\s]+)").find(log)?.groupValues?.getOrNull(1)
            }
        }
    }

    private fun parseLoginUrl(context: Context): String? {
        val sz = ShizukuManager.ensureBound(context) ?: return null
        val log = runCatching { sz.execShell("cat $ADDON_DIR/tsbridge.log 2>/dev/null", 3) }.getOrNull() ?: return null
        return Regex("TSBRIDGE_LOGIN=(https://[^\\s]+)").find(log)?.groupValues?.getOrNull(1)
    }

    private fun verifyElfBinary(file: File) {
        if (!file.exists() || file.length() < 1024) {
            throw IllegalStateException("Downloaded binary is empty or corrupt")
        }
        val magic = ByteArray(4)
        FileInputStream(file).use { it.read(magic) }
        if (magic[0] != 0x7F.toByte() || magic[1] != 'E'.code.toByte() || magic[2] != 'L'.code.toByte() || magic[3] != 'F'.code.toByte()) {
            throw IllegalStateException("Downloaded file is not a valid ELF binary")
        }
    }

    private fun extractSingleBinaryFromTarGz(tgz: File, binaryName: String, outFile: File) {
        GZIPInputStream(BufferedInputStream(FileInputStream(tgz))).use { gis ->
            val header = ByteArray(512)
            while (true) {
                var off = 0
                while (off < 512) {
                    val r = gis.read(header, off, 512 - off)
                    if (r <= 0) break
                    off += r
                }
                if (off < 512 || header.all { it == 0.toByte() }) break
                val name = String(header, 0, 100, Charsets.UTF_8).trimEnd('\u0000').trim()
                val sizeStr = String(header, 124, 12, Charsets.UTF_8).trimEnd('\u0000', ' ').trim()
                val size = sizeStr.toLongOrNull(8) ?: 0L
                val isMatch = name == binaryName || name.endsWith("/$binaryName")
                if (isMatch && size > 0) {
                    FileOutputStream(outFile).use { fos ->
                        val buf = ByteArray(16 * 1024)
                        var remaining = size
                        while (remaining > 0) {
                            val toRead = minOf(buf.size.toLong(), remaining).toInt()
                            val n = gis.read(buf, 0, toRead)
                            if (n <= 0) break
                            fos.write(buf, 0, n)
                            remaining -= n
                        }
                    }
                    return
                } else {
                    val padded = ((size + 511L) / 512L) * 512L
                    var toSkip = padded
                    val skipBuf = ByteArray(8192)
                    while (toSkip > 0) {
                        val n = gis.read(skipBuf, 0, minOf(skipBuf.size.toLong(), toSkip).toInt())
                        if (n <= 0) break
                        toSkip -= n
                    }
                }
            }
        }
        throw IllegalStateException("Binary '$binaryName' not found in archive")
    }
}
