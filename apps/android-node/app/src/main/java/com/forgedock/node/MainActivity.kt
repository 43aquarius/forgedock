package com.forgedock.node

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Button
import android.widget.EditText
import android.widget.RadioGroup
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.mesh.MeshClientService
import com.forgedock.node.shizuku.ShizukuManager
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
    private lateinit var rgEngineMode: RadioGroup
    private lateinit var btnToggleConnect: Button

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
        rgEngineMode = findViewById(R.id.rgEngineMode)
        btnToggleConnect = findViewById(R.id.btnToggleConnect)

        val cfg = NodeConfig.load(this)
        etHubUrl.setText(cfg.hubUrl)
        etNodeId.setText(cfg.nodeId)
        etToken.setText(cfg.token)
        when (cfg.engineMode) {
            EngineMode.AUTO -> rgEngineMode.check(R.id.rbAuto)
            EngineMode.SHIZUKU_ONLY -> rgEngineMode.check(R.id.rbShizuku)
            EngineMode.ACCESSIBILITY_ONLY -> rgEngineMode.check(R.id.rbA11y)
        }

        btnToggleConnect.setOnClickListener {
            saveCurrentSettings()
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
    }

    override fun onResume() {
        super.onResume()
        refreshEngineStatus()
    }

    override fun onDestroy() {
        runCatching { Shizuku.removeRequestPermissionResultListener(shizukuPermListener) }
        super.onDestroy()
    }

    private fun saveCurrentSettings() {
        val mode = when (rgEngineMode.checkedRadioButtonId) {
            R.id.rbShizuku -> EngineMode.SHIZUKU_ONLY
            R.id.rbA11y -> EngineMode.ACCESSIBILITY_ONLY
            else -> EngineMode.AUTO
        }
        NodeConfig.save(
            this,
            NodeSettings(
                hubUrl = etHubUrl.text.toString(),
                nodeId = etNodeId.text.toString(),
                token = etToken.text.toString(),
                engineMode = mode
            )
        )
    }

    private fun refreshEngineStatus() {
        tvShizukuStatus.text = "Shizuku (Stealth HW Input): ${ShizukuManager.statusSummary()}"
        val a11yOn = ForgeDockAccessibilityService.instance != null
        tvA11yStatus.text = "Accessibility Service: ${if (a11yOn) "ON (Tree + Gesture Ready)" else "OFF (Stealth-safe)"}"
    }
}
