package com.forgedock.node

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Button
import android.content.res.ColorStateList
import android.graphics.Color
import android.content.ClipData
import android.content.ClipboardManager
import android.view.MotionEvent
import android.view.View
import android.widget.CheckBox
import android.widget.CompoundButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.EditText
import android.widget.RadioGroup
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.content.ContextCompat
import androidx.core.os.LocaleListCompat
import androidx.lifecycle.lifecycleScope
import com.forgedock.node.a11y.ForgeDockAccessibilityService
import com.forgedock.node.exec.AndroidToolExecutor
import com.forgedock.node.local.AddonKind
import com.forgedock.node.local.AddonManager
import com.forgedock.node.local.AddonStatus
import com.forgedock.node.local.StandaloneServerService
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
    private lateinit var cbOnDemandA11y: CompoundButton
    private lateinit var cbAutoUnlock: CompoundButton
    private lateinit var viewConnDot: View
    private lateinit var rgEngineMode: RadioGroup
    private lateinit var btnToggleConnect: Button
    private lateinit var btnCheckUpdate: Button
    private lateinit var tvLocalMcpStatus: TextView
    private lateinit var tvLocalEndpoints: TextView
    private lateinit var cbAllowLanTs: CheckBox
    private lateinit var btnToggleLocalMcp: Button
    private var updateInProgress = false

    private val shizukuPermListener = Shizuku.OnRequestPermissionResultListener { _, _ ->
        refreshEngineStatus()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        tvConnStatus = findViewById(R.id.tvConnStatus)
        viewConnDot = findViewById(R.id.viewConnDot)
        tvShizukuStatus = findViewById(R.id.tvShizukuStatus)
        tvA11yStatus = findViewById(R.id.tvA11yStatus)
        val svLogs = findViewById<ScrollView>(R.id.svLogs)
        tvLogs = findViewById(R.id.tvLogs)
        val logTouchListener = View.OnTouchListener { _, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE -> {
                    if (svLogs.canScrollVertically(1) || svLogs.canScrollVertically(-1)) {
                        svLogs.parent?.requestDisallowInterceptTouchEvent(true)
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    svLogs.parent?.requestDisallowInterceptTouchEvent(false)
                }
            }
            false
        }
        svLogs.setOnTouchListener(logTouchListener)
        tvLogs.setOnTouchListener(logTouchListener)
        etHubUrl = findViewById(R.id.etHubUrl)
        etNodeId = findViewById(R.id.etNodeId)
        etToken = findViewById(R.id.etToken)
        etUnlockPin = findViewById(R.id.etUnlockPin)
        cbOnDemandA11y = findViewById(R.id.cbOnDemandA11y)
        cbAutoUnlock = findViewById(R.id.cbAutoUnlock)
        rgEngineMode = findViewById(R.id.rgEngineMode)
        btnToggleConnect = findViewById(R.id.btnToggleConnect)
        btnCheckUpdate = findViewById(R.id.btnCheckUpdate)
        btnCheckUpdate.text = getString(R.string.btn_check_update_ver, BuildConfig.VERSION_NAME)
        btnCheckUpdate.setOnClickListener { checkForAppUpdate() }
        findViewById<Button>(R.id.btnSwitchLang).setOnClickListener { toggleLanguage() }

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
                Toast.makeText(this, getString(R.string.toast_pin_required), Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            val ok = NodeConfig.saveUnlockPin(this, pin)
            etUnlockPin.setText("")
            AndroidToolExecutor.resetUnlockLockout()
            refreshPinHint(ok)
            Toast.makeText(
                this,
                getString(if (ok) R.string.toast_pin_saved else R.string.toast_pin_encrypt_failed),
                Toast.LENGTH_SHORT
            ).show()
        }

        findViewById<Button>(R.id.btnClearPin).setOnClickListener {
            NodeConfig.clearUnlockPin(this)
            etUnlockPin.setText("")
            AndroidToolExecutor.resetUnlockLockout()
            refreshPinHint(false)
            Toast.makeText(this, getString(R.string.toast_pin_cleared), Toast.LENGTH_SHORT).show()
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
            MeshClientService.connState.collectLatest { st ->
                tvConnStatus.text = getString(R.string.status_conn_fmt, st.toLabel(this@MainActivity))
                val accent = when (st) {
                    is MeshClientService.ConnState.Connected -> Color.parseColor("#34D399")
                    is MeshClientService.ConnState.Connecting,
                    is MeshClientService.ConnState.Reconnecting -> Color.parseColor("#FBBF24")
                    is MeshClientService.ConnState.MissingConfig -> Color.parseColor("#F87171")
                    MeshClientService.ConnState.Disconnected -> Color.parseColor("#94A3B8")
                }
                tvConnStatus.setTextColor(accent)
                viewConnDot.backgroundTintList = ColorStateList.valueOf(accent)
            }
        }
        lifecycleScope.launch {
            MeshClientService.running.collectLatest { isRun ->
                btnToggleConnect.text = getString(if (isRun) R.string.btn_disconnect else R.string.btn_connect)
                btnToggleConnect.backgroundTintList = ColorStateList.valueOf(
                    Color.parseColor(if (isRun) "#DC2626" else "#2563EB")
                )
            }
        }
        lifecycleScope.launch {
            MeshClientService.logs.collectLatest { log ->
                tvLogs.text = log
            }
        }

        setupSegmentedTabs()
        findViewById<TextView>(R.id.btnCopyLogs).setOnClickListener {
            copyToClipboard("praxlink_logs", tvLogs.text.toString())
            Toast.makeText(this, getString(R.string.toast_logs_copied), Toast.LENGTH_SHORT).show()
        }
        findViewById<TextView>(R.id.btnClearLogs).setOnClickListener {
            MeshClientService.clearLogs()
        }
        setupStandaloneUi(cfg)

        if (NodeConfig.shouldKeepConnected(this) && !MeshClientService.running.value) {
            MeshClientService.ensureRunning(this, "activity_launch")
        }
    }

    override fun onResume() {
        super.onResume()
        refreshEngineStatus()
        lifecycleScope.launch { AddonManager.refreshAll(this@MainActivity) }
    }

    override fun onDestroy() {
        runCatching { Shizuku.removeRequestPermissionResultListener(shizukuPermListener) }
        super.onDestroy()
    }

    private fun isChineseLocale(): Boolean {
        val appLocales = AppCompatDelegate.getApplicationLocales()
        val lang = if (!appLocales.isEmpty) {
            appLocales[0]?.language
        } else {
            resources.configuration.locales[0]?.language
        }
        return lang?.startsWith("zh", ignoreCase = true) == true
    }

    private fun toggleLanguage() {
        val nextTag = if (isChineseLocale()) "en" else "zh-CN"
        AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(nextTag))
    }

    private fun refreshPinHint(hasPin: Boolean) {
        etUnlockPin.hint = getString(if (hasPin) R.string.hint_pin_saved else R.string.hint_pin_empty)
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
        tvShizukuStatus.text = getString(R.string.status_shizuku_fmt, ShizukuManager.statusSummary(this))
        val a11yOn = ForgeDockAccessibilityService.instance != null
        val a11yText = getString(if (a11yOn) R.string.a11y_state_on else R.string.a11y_state_off)
        tvA11yStatus.text = getString(R.string.status_a11y_fmt, a11yText)
    }

    private fun checkForAppUpdate() {
        if (updateInProgress) return
        updateInProgress = true
        btnCheckUpdate.isEnabled = false
        btnCheckUpdate.text = getString(R.string.btn_checking_github)
        lifecycleScope.launch {
            try {
                val info = withContext(Dispatchers.IO) { AppUpdater.checkLatestRelease() }
                if (!info.hasUpdate) {
                    Toast.makeText(
                        this@MainActivity,
                        getString(R.string.toast_up_to_date, info.currentVersion),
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
                    getString(R.string.toast_update_check_failed, t.message ?: ""),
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
            getString(R.string.update_unknown_size)
        }
        val notes = info.releaseNotes.take(800)
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.update_dialog_title, info.latestVersion))
            .setMessage(getString(R.string.update_dialog_msg, info.currentVersion, info.latestVersion, sizeStr, notes))
            .setPositiveButton(getString(R.string.update_btn_github)) { _, _ ->
                startDownloadAndInstall(info)
            }
            .setNegativeButton(getString(R.string.update_btn_later), null)
            .show()
    }

    private fun startDownloadAndInstall(info: UpdateInfo) {
        if (updateInProgress) return
        updateInProgress = true
        btnCheckUpdate.isEnabled = false
        btnCheckUpdate.text = getString(R.string.btn_downloading_ver, info.latestVersion, 0)
        lifecycleScope.launch {
            try {
                val apkFile = withContext(Dispatchers.IO) {
                    AppUpdater.downloadApk(this@MainActivity, info) { pct ->
                        runOnUiThread {
                            btnCheckUpdate.text = getString(R.string.btn_downloading_ver, info.latestVersion, pct)
                        }
                    }
                }
                btnCheckUpdate.text = getString(R.string.btn_installing_ver, info.latestVersion)
                val silent = withContext(Dispatchers.IO) {
                    AppUpdater.installApk(this@MainActivity, apkFile)
                }
                Toast.makeText(
                    this@MainActivity,
                    getString(if (silent) R.string.toast_installing_shizuku else R.string.toast_installer_opened, info.latestVersion),
                    Toast.LENGTH_LONG
                ).show()
            } catch (t: Throwable) {
                MeshClientService.appendLog("Update failed: ${t.message}")
                Toast.makeText(
                    this@MainActivity,
                    getString(R.string.toast_update_failed, t.message ?: ""),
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
        btnCheckUpdate.text = getString(R.string.btn_check_update_ver, BuildConfig.VERSION_NAME)
    }

    private fun setupStandaloneUi(cfg: NodeSettings) {
        tvLocalMcpStatus = findViewById(R.id.tvLocalMcpStatus)
        tvLocalEndpoints = findViewById(R.id.tvLocalEndpoints)
        cbAllowLanTs = findViewById(R.id.cbAllowLanTs)
        btnToggleLocalMcp = findViewById(R.id.btnToggleLocalMcp)

        cbAllowLanTs.isChecked = cfg.localMcpAllowLan
        cbAllowLanTs.setOnCheckedChangeListener { _, isChecked ->
            val cur = NodeConfig.load(this)
            NodeConfig.saveLocalServerConfig(this, cur.localMcpPort, isChecked)
            if (StandaloneServerService.running.value) {
                StandaloneServerService.start(this)
            }
        }

        btnToggleLocalMcp.setOnClickListener {
            val cur = NodeConfig.load(this)
            NodeConfig.saveLocalServerConfig(this, cur.localMcpPort, cbAllowLanTs.isChecked)
            if (StandaloneServerService.running.value) {
                StandaloneServerService.stop(this)
            } else {
                StandaloneServerService.start(this)
            }
        }

        findViewById<Button>(R.id.btnCopyMcp).setOnClickListener {
            val cur = NodeConfig.load(this)
            val ep = StandaloneServerService.endpoints.value.firstOrNull()?.second
                ?: "http://127.0.0.1:${cur.localMcpPort}/mcp"
            val snippet = """{"url":"$ep","headers":{"Authorization":"Bearer ${cur.localMcpToken}"}}"""
            copyToClipboard("mcp_config", snippet)
            Toast.makeText(this, getString(R.string.toast_mcp_copied), Toast.LENGTH_SHORT).show()
        }

        findViewById<Button>(R.id.btnResetLocalToken).setOnClickListener {
            NodeConfig.regenerateLocalToken(this)
            Toast.makeText(this, getString(R.string.toast_token_reset), Toast.LENGTH_SHORT).show()
        }

        lifecycleScope.launch {
            StandaloneServerService.running.collectLatest { isRun ->
                val cur = NodeConfig.load(this@MainActivity)
                btnToggleLocalMcp.text = getString(if (isRun) R.string.btn_stop_local else R.string.btn_start_local)
                btnToggleLocalMcp.backgroundTintList = ColorStateList.valueOf(
                    Color.parseColor(if (isRun) "#DC2626" else "#10B981")
                )
                val bind = if (cur.localMcpAllowLan) "0.0.0.0:${cur.localMcpPort}" else "127.0.0.1:${cur.localMcpPort}"
                tvLocalMcpStatus.text = if (isRun) {
                    getString(R.string.status_local_running, bind)
                } else {
                    getString(R.string.status_local_stopped)
                }
                tvLocalMcpStatus.setTextColor(Color.parseColor(if (isRun) "#34D399" else "#E2E8F0"))
            }
        }

        lifecycleScope.launch {
            StandaloneServerService.endpoints.collectLatest { eps ->
                if (eps.isEmpty()) {
                    tvLocalEndpoints.visibility = View.GONE
                } else {
                    tvLocalEndpoints.visibility = View.VISIBLE
                    tvLocalEndpoints.text = eps.joinToString("\n") { "${it.first}: ${it.second}" }
                }
            }
        }

        bindAddonRow(
            AddonKind.CLOUDFLARED,
            findViewById(R.id.tvAddonCfStatus),
            findViewById(R.id.btnAddonCfAction),
            findViewById(R.id.btnAddonCfCfg),
            findViewById(R.id.btnAddonCfDel)
        )
        bindAddonRow(
            AddonKind.NGROK,
            findViewById(R.id.tvAddonNgrokStatus),
            findViewById(R.id.btnAddonNgrokAction),
            findViewById(R.id.btnAddonNgrokCfg),
            findViewById(R.id.btnAddonNgrokDel)
        )
        bindAddonRow(
            AddonKind.TSBRIDGE,
            findViewById(R.id.tvAddonTsStatus),
            findViewById(R.id.btnAddonTsAction),
            findViewById(R.id.btnAddonTsCfg),
            findViewById(R.id.btnAddonTsDel)
        )
    }

    private fun bindAddonRow(
        kind: AddonKind,
        tvStatus: TextView,
        btnAction: Button,
        btnCfg: Button,
        btnDel: Button
    ) {
        btnCfg.setOnClickListener { showAddonConfigDialog(kind) }
        btnDel.setOnClickListener {
            lifecycleScope.launch { AddonManager.uninstall(this@MainActivity, kind) }
        }
        btnAction.setOnClickListener {
            val st = AddonManager.statuses.value[kind] ?: AddonStatus.NotInstalled
            lifecycleScope.launch {
                when (st) {
                    is AddonStatus.NotInstalled, is AddonStatus.Error -> {
                        val res = AddonManager.downloadAndInstall(this@MainActivity, kind)
                        res.onFailure { e ->
                            Toast.makeText(this@MainActivity, e.message ?: "Download failed", Toast.LENGTH_LONG).show()
                        }
                    }
                    is AddonStatus.Installed -> {
                        val res = AddonManager.startTunnel(this@MainActivity, kind)
                        res.onFailure { e ->
                            Toast.makeText(this@MainActivity, e.message ?: "Start failed", Toast.LENGTH_LONG).show()
                        }
                    }
                    is AddonStatus.Running, is AddonStatus.AuthRequired, is AddonStatus.Starting -> {
                        AddonManager.stopTunnel(this@MainActivity, kind)
                    }
                    is AddonStatus.Downloading -> Unit
                }
            }
        }

        lifecycleScope.launch {
            AddonManager.statuses.collectLatest { map ->
                val st = map[kind] ?: AddonStatus.NotInstalled
                when (st) {
                    AddonStatus.NotInstalled -> {
                        tvStatus.text = getString(R.string.addon_not_installed, kind.approxSizeLabel)
                        tvStatus.setTextColor(Color.parseColor("#94A3B8"))
                        tvStatus.setOnClickListener(null)
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_download)
                        btnDel.visibility = View.GONE
                    }
                    is AddonStatus.Downloading -> {
                        tvStatus.text = getString(R.string.addon_downloading, st.percent)
                        tvStatus.setTextColor(Color.parseColor("#FBBF24"))
                        btnAction.isEnabled = false
                        btnDel.visibility = View.GONE
                    }
                    AddonStatus.Installed -> {
                        tvStatus.text = getString(R.string.addon_installed)
                        tvStatus.setTextColor(Color.parseColor("#93C5FD"))
                        tvStatus.setOnClickListener(null)
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_start)
                        btnDel.visibility = View.VISIBLE
                    }
                    AddonStatus.Starting -> {
                        tvStatus.text = getString(R.string.addon_starting)
                        tvStatus.setTextColor(Color.parseColor("#FBBF24"))
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_stop)
                        btnDel.visibility = View.VISIBLE
                    }
                    is AddonStatus.Running -> {
                        tvStatus.text = getString(R.string.addon_running, st.publicUrl)
                        tvStatus.setTextColor(Color.parseColor("#34D399"))
                        tvStatus.setOnClickListener {
                            copyToClipboard(kind.id, st.publicUrl)
                            Toast.makeText(this@MainActivity, getString(R.string.toast_url_copied), Toast.LENGTH_SHORT).show()
                        }
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_stop)
                        btnDel.visibility = View.VISIBLE
                    }
                    is AddonStatus.AuthRequired -> {
                        tvStatus.text = "${getString(R.string.addon_auth_needed)}: ${st.loginUrl}"
                        tvStatus.setTextColor(Color.parseColor("#FBBF24"))
                        tvStatus.setOnClickListener {
                            copyToClipboard("tailscale_login", st.loginUrl)
                            Toast.makeText(this@MainActivity, getString(R.string.toast_url_copied), Toast.LENGTH_SHORT).show()
                        }
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_stop)
                        btnDel.visibility = View.VISIBLE
                    }
                    is AddonStatus.Error -> {
                        tvStatus.text = st.message
                        tvStatus.setTextColor(Color.parseColor("#F87171"))
                        btnAction.isEnabled = true
                        btnAction.text = getString(R.string.btn_addon_download)
                        btnDel.visibility = View.VISIBLE
                    }
                }
            }
        }
    }

    private fun showAddonConfigDialog(kind: AddonKind) {
        val cfg = NodeConfig.load(this)
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 24, 48, 12)
        }
        when (kind) {
            AddonKind.CLOUDFLARED -> {
                val et = EditText(this).apply {
                    hint = getString(R.string.dialog_cf_hint)
                    setText(cfg.cfTunnelToken)
                }
                container.addView(et)
                AlertDialog.Builder(this)
                    .setTitle(R.string.dialog_cf_title)
                    .setView(container)
                    .setPositiveButton(R.string.btn_save) { _, _ ->
                        NodeConfig.saveCloudflareConfig(this, et.text.toString())
                    }
                    .setNegativeButton(R.string.btn_cancel, null)
                    .show()
            }
            AddonKind.NGROK -> {
                val etToken = EditText(this).apply {
                    hint = getString(R.string.dialog_ngrok_token_hint)
                    setText(cfg.ngrokAuthToken)
                }
                val etDomain = EditText(this).apply {
                    hint = getString(R.string.dialog_ngrok_domain_hint)
                    setText(cfg.ngrokDomain)
                }
                container.addView(etToken)
                container.addView(etDomain)
                AlertDialog.Builder(this)
                    .setTitle(R.string.dialog_ngrok_title)
                    .setView(container)
                    .setPositiveButton(R.string.btn_save) { _, _ ->
                        NodeConfig.saveNgrokConfig(this, etToken.text.toString(), etDomain.text.toString())
                    }
                    .setNegativeButton(R.string.btn_cancel, null)
                    .show()
            }
            AddonKind.TSBRIDGE -> {
                val etKey = EditText(this).apply {
                    hint = getString(R.string.dialog_ts_key_hint)
                    setText(cfg.tsAuthKey)
                }
                val cbFunnel = CheckBox(this).apply {
                    text = getString(R.string.dialog_ts_funnel)
                    isChecked = cfg.tsFunnelEnabled
                }
                container.addView(etKey)
                container.addView(cbFunnel)
                AlertDialog.Builder(this)
                    .setTitle(R.string.dialog_ts_title)
                    .setView(container)
                    .setPositiveButton(R.string.btn_save) { _, _ ->
                        NodeConfig.saveTailscaleConfig(this, etKey.text.toString(), cbFunnel.isChecked)
                    }
                    .setNegativeButton(R.string.btn_cancel, null)
                    .show()
            }
        }
    }

    private fun copyToClipboard(label: String, text: String) {
        val cm = getSystemService(ClipboardManager::class.java)
        cm.setPrimaryClip(ClipData.newPlainText(label, text))
    }

    private fun setupSegmentedTabs() {
        val tabHub = findViewById<TextView>(R.id.tabHub)
        val tabStandalone = findViewById<TextView>(R.id.tabStandalone)
        val tabSystem = findViewById<TextView>(R.id.tabSystem)
        val panelHub = findViewById<View>(R.id.panelHub)
        val panelStandalone = findViewById<View>(R.id.panelStandalone)
        val panelSystem = findViewById<View>(R.id.panelSystem)

        val tabs = listOf(tabHub, tabStandalone, tabSystem)
        val panels = listOf(panelHub, panelStandalone, panelSystem)

        fun selectTab(index: Int) {
            tabs.forEachIndexed { i, tv ->
                val active = (i == index)
                tv.setBackgroundResource(if (active) R.drawable.bg_segment_active else 0)
                tv.setTextColor(Color.parseColor(if (active) "#F8FAFC" else "#94A3B8"))
            }
            panels.forEachIndexed { i, v ->
                v.visibility = if (i == index) View.VISIBLE else View.GONE
            }
        }

        tabHub.setOnClickListener { selectTab(0) }
        tabStandalone.setOnClickListener { selectTab(1) }
        tabSystem.setOnClickListener { selectTab(2) }
        selectTab(0)
    }
}
