package com.forgedock.node

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.RadioGroup
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.exec.AndroidToolExecutor
import com.forgedock.node.mesh.MeshClientService
import com.forgedock.node.shizuku.ShizukuManager
import com.forgedock.node.update.AppUpdater
import com.forgedock.node.update.UpdateInfo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import rikka.shizuku.Shizuku

class MainActivity : AppCompatActivity() {

    private lateinit var tvConnStatus: TextView
    private lateinit var tvShizukuStatus: TextView
    private lateinit var tvA11yStatus: TextView
    private lateinit var tvLogs: TextView
    private lateinit var etHubUrl: EditText
    private lateinit var etNodeId: EditText
    private lateinit var etToken: EditText
    private lateinit var etUnlockPin: EditText
    private lateinit var cbOnDemandA11y: CheckBox
    private lateinit var cbAutoUnlock: CheckBox
    private lateinit var rgEngineMode: RadioGroup
    private lateinit var btnToggleConnect: Button
    private lateinit var btnCheckUpdate: Button
    private var updateInProgress = false

    private val shizukuPermListener = Shizuku.OnRequestPermissionResultListener { _, _ ->
        refreshEngineStatus()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        tvConnStatus = findViewById(R.id.tvConnStatus)
        tvShizukuStatus = findViewById(R.id.tvShizukuStatus)
        tvA11yStatus = findViewById(R.id.tvA11yStatus)
        tvLogs = findViewById(R.id.tvLogs)
        etHubUrl = findViewById(R.id.etHubUrl)
        etNodeId = findViewById(R.id.etNodeId)
        etToken = findViewById(R.id.etToken)
        etUnlockPin = findViewById(R.id.etUnlockPin)
        cbOnDemandA11y = findViewById(R.id.cbOnDemandA11y)
        cbAutoUnlock = findViewById(R.id.cbAutoUnlock)
        rgEngineMode = findViewById(R.id.rgEngineMode)
        btnToggleConnect = findViewById(R.id.btnToggleConnect)
        btnCheckUpdate = findViewById(R.id.btnCheckUpdate)
        btnCheckUpdate.text = "Check Update (v${BuildConfig.VERSION_NAME})"
        btnCheckUpdate.setOnClickListener { checkForAppUpdate() }

        val cfg = NodeConfig.load(this)
        etHubUrl.setText(cfg.hubUrl)
        etNodeId.setText(cfg.nodeId)
        etToken.setText(cfg.token)
        cbOnDemandA11y.isChecked = cfg.onDemandA11y
        cbAutoUnlock.isChecked = cfg.autoUnlock
        refreshPinHint(cfg.hasUnlockPin)
        when (cfg.engineMode) {
            EngineMode.AUTO -> rgEngineMode.check(R.id.rbAuto)
            EngineMode.SHIZUKU_ONLY -> rgEngineMode.check(R.id.rbShizuku)
            EngineMode.ACCESSIBILITY_ONLY -> rgEngineMode.check(R.id.rbA11y)
        }

        cbOnDemandA11y.setOnCheckedChangeListener { _, _ -> saveCurrentSettings(savePin = false) }
        cbAutoUnlock.setOnCheckedChangeListener { _, _ ->
            AndroidToolExecutor.resetUnlockLockout()
            saveCurrentSettings(savePin = false)
        }

        findViewById<Button>(R.id.btnSavePin).setOnClickListener {
            val pin = etUnlockPin.text.toString().trim()
            if (pin.isEmpty()) {
                Toast.makeText(this, "Please enter lock PIN/password first", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            val ok = NodeConfig.saveUnlockPin(this, pin)
            etUnlockPin.setText("")
            AndroidToolExecutor.resetUnlockLockout()
            refreshPinHint(ok)
            Toast.makeText(
                this,
                if (ok) "Lock PIN saved (Keystore AES-GCM encrypted)" else "Failed to encrypt PIN",
                Toast.LENGTH_SHORT
            ).show()
        }

        findViewById<Button>(R.id.btnClearPin).setOnClickListener {
            NodeConfig.clearUnlockPin(this)
            etUnlockPin.setText("")
            AndroidToolExecutor.resetUnlockLockout()
            refreshPinHint(false)
            Toast.makeText(this, "Saved PIN cleared", Toast.LENGTH_SHORT).show()
        }

        btnToggleConnect.setOnClickListener {
            saveCurrentSettings(savePin = true)
            if (MeshClientService.running.value) {
                startService(Intent(this, MeshClientService::class.java).setAction(MeshClientService.ACTION_STOP))
            } else {
                val intent = Intent(this, MeshClientService::class.java).setAction(MeshClientService.ACTION_START)
                ContextCompat.startForegroundService(this, intent)
            }
        }

        findViewById<Button>(R.id.btnShizukuPerm).setOnClickListener {
            ShizukuManager.requestPermission()
            refreshEngineStatus()
        }

        findViewById<Button>(R.id.btnA11ySettings).setOnClickListener {
            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
        }

        findViewById<Button>(R.id.btnBatteryOpt).setOnClickListener {
            val pm = getSystemService(PowerManager::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !pm.isIgnoringBatteryOptimizations(packageName)) {
                val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS)
                    .setData(Uri.parse("package:$packageName"))
                startActivity(intent)
            }
        }

        runCatching { Shizuku.addRequestPermissionResultListener(shizukuPermListener) }

        lifecycleScope.launch {
            MeshClientService.status.collectLatest { st ->
                tvConnStatus.text = "Status: $st"
            }
        }
        lifecycleScope.launch {
            MeshClientService.running.collectLatest { isRun ->
                btnToggleConnect.text = if (isRun) "Disconnect" else "Connect to Hub"
            }
        }
        lifecycleScope.launch {
            MeshClientService.logs.collectLatest { log ->
                tvLogs.text = log
            }
        }

        if (NodeConfig.shouldKeepConnected(this) && !MeshClientService.running.value) {
            MeshClientService.ensureRunning(this, "activity_launch")
        }
    }

    override fun onResume() {
        super.onResume()
        refreshEngineStatus()
    }

    override fun onDestroy() {
        runCatching { Shizuku.removeRequestPermissionResultListener(shizukuPermListener) }
        super.onDestroy()
    }

    private fun refreshPinHint(hasPin: Boolean) {
        etUnlockPin.hint = if (hasPin) {
            "PIN saved (encrypted) — enter new to replace"
        } else {
            "Enter lock screen PIN / password (stored locally)"
        }
    }

    private fun saveCurrentSettings(savePin: Boolean) {
        val mode = when (rgEngineMode.checkedRadioButtonId) {
            R.id.rbShizuku -> EngineMode.SHIZUKU_ONLY
            R.id.rbA11y -> EngineMode.ACCESSIBILITY_ONLY
            else -> EngineMode.AUTO
        }
        if (savePin) {
            val pin = etUnlockPin.text.toString().trim()
            if (pin.isNotEmpty()) {
                val ok = NodeConfig.saveUnlockPin(this, pin)
                etUnlockPin.setText("")
                AndroidToolExecutor.resetUnlockLockout()
                refreshPinHint(ok)
            }
        }
        NodeConfig.save(
            this,
            NodeSettings(
                hubUrl = etHubUrl.text.toString(),
                nodeId = etNodeId.text.toString(),
                token = etToken.text.toString(),
                engineMode = mode,
                onDemandA11y = cbOnDemandA11y.isChecked,
                autoUnlock = cbAutoUnlock.isChecked
            )
        )
    }

    private fun refreshEngineStatus() {
        tvShizukuStatus.text = "Shizuku (Stealth HW Input): ${ShizukuManager.statusSummary()}"
        val a11yOn = ForgeDockAccessibilityService.instance != null
        tvA11yStatus.text = "Accessibility Service: ${if (a11yOn) "ON (Tree + Gesture Ready)" else "OFF (Stealth-safe)"}"
    }

    private fun checkForAppUpdate() {
        if (updateInProgress) return
        updateInProgress = true
        btnCheckUpdate.isEnabled = false
        btnCheckUpdate.text = "Checking GitHub..."
        lifecycleScope.launch {
            try {
                val info = withContext(Dispatchers.IO) { AppUpdater.checkLatestRelease() }
                if (!info.hasUpdate) {
                    Toast.makeText(
                        this@MainActivity,
                        "Already up to date (v${info.currentVersion})",
                        Toast.LENGTH_SHORT
                    ).show()
                    resetUpdateButton()
                } else {
                    resetUpdateButton()
                    showUpdateDialog(info)
                }
            } catch (t: Throwable) {
                MeshClientService.appendLog("Update check failed: ${t.message}")
                Toast.makeText(
                    this@MainActivity,
                    "Update check failed: ${t.message}",
                    Toast.LENGTH_LONG
                ).show()
                resetUpdateButton()
            }
        }
    }

    private fun showUpdateDialog(info: UpdateInfo) {
        val sizeStr = if (info.apkSizeBytes > 0) {
            String.format("%.1f MB", info.apkSizeBytes / (1024.0 * 1024.0))
        } else {
            "unknown size"
        }
        val notes = info.releaseNotes.take(800)
        AlertDialog.Builder(this)
            .setTitle("Update Available: v${info.latestVersion}")
            .setMessage("Current: v${info.currentVersion}\nLatest: v${info.latestVersion} ($sizeStr)\n\n$notes")
            .setPositiveButton("Update (GitHub)") { _, _ ->
                startDownloadAndInstall(info, preferMirror = false)
            }
            .setNeutralButton("Mirror (CN)") { _, _ ->
                startDownloadAndInstall(info, preferMirror = true)
            }
            .setNegativeButton("Later", null)
            .show()
    }

    private fun startDownloadAndInstall(info: UpdateInfo, preferMirror: Boolean) {
        if (updateInProgress) return
        updateInProgress = true
        btnCheckUpdate.isEnabled = false
        btnCheckUpdate.text = "Downloading v${info.latestVersion}... 0%"
        lifecycleScope.launch {
            try {
                val apkFile = withContext(Dispatchers.IO) {
                    AppUpdater.downloadApk(this@MainActivity, info, preferMirror) { pct ->
                        runOnUiThread {
                            btnCheckUpdate.text = "Downloading v${info.latestVersion}... $pct%"
                        }
                    }
                }
                btnCheckUpdate.text = "Installing v${info.latestVersion}..."
                val silent = withContext(Dispatchers.IO) {
                    AppUpdater.installApk(this@MainActivity, apkFile)
                }
                Toast.makeText(
                    this@MainActivity,
                    if (silent) "Installing v${info.latestVersion} via Shizuku..." else "Installer opened for v${info.latestVersion}",
                    Toast.LENGTH_LONG
                ).show()
            } catch (t: Throwable) {
                MeshClientService.appendLog("Update failed: ${t.message}")
                Toast.makeText(
                    this@MainActivity,
                    "Update failed: ${t.message}",
                    Toast.LENGTH_LONG
                ).show()
            } finally {
                resetUpdateButton()
            }
        }
    }

    private fun resetUpdateButton() {
        updateInProgress = false
        btnCheckUpdate.isEnabled = true
        btnCheckUpdate.text = "Check Update (v${BuildConfig.VERSION_NAME})"
    }
}
