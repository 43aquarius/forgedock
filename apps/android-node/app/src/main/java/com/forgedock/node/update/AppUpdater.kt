package com.forgedock.node.update

import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import com.forgedock.node.BuildConfig
import com.forgedock.node.mesh.MeshClientService
import com.forgedock.node.shizuku.ShizukuManager
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.TimeUnit

data class UpdateInfo(
    val currentVersion: String,
    val latestVersion: String,
    val hasUpdate: Boolean,
    val releaseNotes: String,
    val downloadUrl: String,
    val mirrorUrl: String,
    val apkSizeBytes: Long
)

object AppUpdater {
    private const val REPO_LATEST_API = "https://api.github.com/repos/43aquarius/forgedock/releases/latest"
    private const val MIRROR_APK_URL = "https://dedede.eu.cc/dl/forgedock-android.apk"
    private const val APK_ASSET_NAME = "forgedock-android.apk"

    private val apiClient = OkHttpClient.Builder()
        .connectTimeout(12, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

    private val dlClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

    fun checkLatestRelease(): UpdateInfo {
        val req = Request.Builder()
            .url(REPO_LATEST_API)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "ForgeDock-Android/${BuildConfig.VERSION_NAME}")
            .build()

        apiClient.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IllegalStateException("GitHub API HTTP ${resp.code}")
            }
            val bodyStr = resp.body?.string() ?: throw IllegalStateException("Empty GitHub API response")
            val json = JSONObject(bodyStr)
            val tag = json.optString("tag_name", "").trim()
            val latest = tag.removePrefix("v").removePrefix("V")
            if (latest.isEmpty()) {
                throw IllegalStateException("Missing tag_name in release")
            }

            var apkUrl = ""
            var apkSize = 0L
            val assets = json.optJSONArray("assets")
            if (assets != null) {
                for (i in 0 until assets.length()) {
                    val a = assets.optJSONObject(i) ?: continue
                    if (a.optString("name") == APK_ASSET_NAME) {
                        apkUrl = a.optString("browser_download_url", "")
                        apkSize = a.optLong("size", 0L)
                        break
                    }
                }
            }
            if (apkUrl.isEmpty()) {
                apkUrl = "https://github.com/43aquarius/forgedock/releases/download/$tag/$APK_ASSET_NAME"
            }

            val notes = json.optString("body", "").trim().ifEmpty { "Release $tag" }
            val current = BuildConfig.VERSION_NAME
            return UpdateInfo(
                currentVersion = current,
                latestVersion = latest,
                hasUpdate = isNewerVersion(latest, current),
                releaseNotes = notes,
                downloadUrl = apkUrl,
                mirrorUrl = MIRROR_APK_URL,
                apkSizeBytes = apkSize
            )
        }
    }

    fun isNewerVersion(remote: String, local: String): Boolean {
        val r = remote.split(".", "-", "_").mapNotNull { it.toIntOrNull() }
        val l = local.split(".", "-", "_").mapNotNull { it.toIntOrNull() }
        val maxLen = maxOf(r.size, l.size)
        for (i in 0 until maxLen) {
            val rv = r.getOrElse(i) { 0 }
            val lv = l.getOrElse(i) { 0 }
            if (rv != lv) return rv > lv
        }
        return false
    }

    fun downloadApk(
        context: Context,
        info: UpdateInfo,
        preferMirror: Boolean = false,
        onProgress: (Int) -> Unit
    ): File {
        val urls = if (preferMirror) {
            listOf(info.mirrorUrl, info.downloadUrl)
        } else {
            listOf(info.downloadUrl, info.mirrorUrl)
        }
        val outDir = context.externalCacheDir ?: context.cacheDir
        val outFile = File(outDir, "forgedock-update-${info.latestVersion}.apk")
        var lastError: Throwable? = null

        for (url in urls.distinct()) {
            val tmpFile = File(outDir, "forgedock-update.tmp")
            try {
                MeshClientService.appendLog("Downloading update from $url")
                val req = Request.Builder()
                    .url(url)
                    .header("User-Agent", "ForgeDock-Android/${BuildConfig.VERSION_NAME}")
                    .build()
                dlClient.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) {
                        throw IllegalStateException("Download HTTP ${resp.code}")
                    }
                    val body = resp.body ?: throw IllegalStateException("Empty APK body")
                    val total = body.contentLength().takeIf { it > 0 } ?: info.apkSizeBytes
                    var downloaded = 0L
                    var lastPct = -1
                    body.byteStream().use { input ->
                        FileOutputStream(tmpFile).use { output ->
                            val buf = ByteArray(16 * 1024)
                            while (true) {
                                val read = input.read(buf)
                                if (read <= 0) break
                                output.write(buf, 0, read)
                                downloaded += read
                                if (total > 0) {
                                    val pct = ((downloaded * 100L) / total).toInt().coerceIn(0, 100)
                                    if (pct != lastPct) {
                                        lastPct = pct
                                        onProgress(pct)
                                    }
                                }
                            }
                        }
                    }
                }
                if (tmpFile.length() < 1024 * 512) {
                    throw IllegalStateException("Downloaded APK too small (${tmpFile.length()} bytes)")
                }
                if (outFile.exists()) outFile.delete()
                if (!tmpFile.renameTo(outFile)) {
                    tmpFile.copyTo(outFile, overwrite = true)
                    tmpFile.delete()
                }
                onProgress(100)
                return outFile
            } catch (t: Throwable) {
                lastError = t
                runCatching { tmpFile.delete() }
                MeshClientService.appendLog("Update download failed ($url): ${t.message}")
            }
        }
        throw IllegalStateException("All update download sources failed: ${lastError?.message}", lastError)
    }

    /**
     * Installs the downloaded APK.
     * Uses Shizuku silent `pm install -r` when authorized; falls back to Android system installer.
     * Returns true if Shizuku silent install was dispatched, false if system installer UI was opened.
     */
    fun installApk(context: Context, apkFile: File): Boolean {
        val sz = ShizukuManager.ensureBound(context)
        if (sz != null) {
            val qPath = "'" + apkFile.absolutePath.replace("'", "'\\''") + "'"
            val cmd = "setsid sh -c 'sleep 1; pm install -r \"\$1\" && (am broadcast -a com.forgedock.node.KEEPALIVE_TICK -n com.forgedock.node/.mesh.BootAndUpgradeReceiver || am start -n com.forgedock.node/.MainActivity)' _ $qPath </dev/null >/dev/null 2>&1 &"
            val launched = runCatching {
                sz.execShell(cmd, 5)
                true
            }.getOrDefault(false)
            if (launched) {
                MeshClientService.appendLog("Triggered Shizuku silent update: ${apkFile.name}")
                return true
            }
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !context.packageManager.canRequestPackageInstalls()) {
            val permIntent = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES).apply {
                data = android.net.Uri.parse("package:${context.packageName}")
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(permIntent)
            throw IllegalStateException("Please allow 'Install unknown apps' for ForgeDock Node, then tap Install again")
        }

        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", apkFile)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(intent)
        return false
    }
}