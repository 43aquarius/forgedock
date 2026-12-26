package com.forgedock.node

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

enum class EngineMode {
    AUTO,
    SHIZUKU_ONLY,
    ACCESSIBILITY_ONLY
}

data class NodeSettings(
    val hubUrl: String,
    val nodeId: String,
    val token: String,
    val engineMode: EngineMode,
    val onDemandA11y: Boolean = false,
    val autoUnlock: Boolean = false,
    val hasUnlockPin: Boolean = false,
    val keepConnected: Boolean = false,
    val localMcpPort: Int = 8765,
    val localMcpAllowLan: Boolean = false,
    val localMcpToken: String = "",
    val cfTunnelToken: String = "",
    val ngrokAuthToken: String = "",
    val ngrokDomain: String = "",
    val tsAuthKey: String = "",
    val tsFunnelEnabled: Boolean = true
)

object NodeConfig {
    private const val PREFS = "forgedock_node_prefs"
    private const val KEY_UNLOCK_PIN_ENC = "unlock_pin_enc"
    private const val KEYSTORE_ALIAS = "forgedock_unlock_pin_v1"
    private const val KEY_KEEP_CONNECTED = "keep_connected"

    private fun generateRandomToken(): String {
        val bytes = ByteArray(24)
        SecureRandom().nextBytes(bytes)
        return Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
    }

    fun load(context: Context): NodeSettings {
        val sp = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val defaultId = ("phone-" + Build.MODEL.lowercase().replace(Regex("[^a-z0-9]+"), "-")).trim('-')
        val modeName = sp.getString("engine_mode", EngineMode.AUTO.name) ?: EngineMode.AUTO.name
        val mode = runCatching { EngineMode.valueOf(modeName) }.getOrDefault(EngineMode.AUTO)
        val hasPin = !sp.getString(KEY_UNLOCK_PIN_ENC, null).isNullOrBlank()
        var localToken = sp.getString("local_mcp_token", null)
        if (localToken.isNullOrBlank()) {
            localToken = generateRandomToken()
            sp.edit().putString("local_mcp_token", localToken).apply()
        }
        return NodeSettings(
            hubUrl = sp.getString("hub_url", "") ?: "",
            nodeId = sp.getString("node_id", defaultId) ?: defaultId,
            token = sp.getString("token", "") ?: "",
            engineMode = mode,
            onDemandA11y = sp.getBoolean("on_demand_a11y", false),
            autoUnlock = sp.getBoolean("auto_unlock", false),
            hasUnlockPin = hasPin,
            keepConnected = sp.getBoolean(KEY_KEEP_CONNECTED, false),
            localMcpPort = sp.getInt("local_mcp_port", 8765).coerceIn(1024, 65535),
            localMcpAllowLan = sp.getBoolean("local_mcp_allow_lan", false),
            localMcpToken = localToken,
            cfTunnelToken = sp.getString("cf_tunnel_token", "") ?: "",
            ngrokAuthToken = sp.getString("ngrok_auth_token", "") ?: "",
            ngrokDomain = sp.getString("ngrok_domain", "") ?: "",
            tsAuthKey = sp.getString("ts_auth_key", "") ?: "",
            tsFunnelEnabled = sp.getBoolean("ts_funnel_enabled", true)
        )
    }

    fun save(context: Context, settings: NodeSettings) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("hub_url", settings.hubUrl.trim())
            .putString("node_id", settings.nodeId.trim())
            .putString("token", settings.token.trim())
            .putString("engine_mode", settings.engineMode.name)
            .putBoolean("on_demand_a11y", settings.onDemandA11y)
            .putBoolean("auto_unlock", settings.autoUnlock)
            .apply()
    }

    fun saveLocalServerConfig(context: Context, port: Int, allowLan: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putInt("local_mcp_port", port.coerceIn(1024, 65535))
            .putBoolean("local_mcp_allow_lan", allowLan)
            .apply()
    }

    fun regenerateLocalToken(context: Context): String {
        val next = generateRandomToken()
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("local_mcp_token", next)
            .apply()
        return next
    }

    fun saveCloudflareConfig(context: Context, token: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("cf_tunnel_token", token.trim())
            .apply()
    }

    fun saveNgrokConfig(context: Context, authToken: String, domain: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("ngrok_auth_token", authToken.trim())
            .putString("ngrok_domain", domain.trim())
            .apply()
    }

    fun saveTailscaleConfig(context: Context, authKey: String, funnelEnabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("ts_auth_key", authKey.trim())
            .putBoolean("ts_funnel_enabled", funnelEnabled)
            .apply()
    }

    fun setKeepConnected(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_KEEP_CONNECTED, enabled)
            .commit()
    }

    fun shouldKeepConnected(context: Context): Boolean {
        val cfg = load(context)
        return cfg.keepConnected && cfg.hubUrl.isNotBlank() && cfg.token.isNotBlank()
    }

    fun saveUnlockPin(context: Context, pin: String): Boolean {
        val cleaned = pin.trim()
        if (cleaned.isEmpty()) {
            clearUnlockPin(context)
            return true
        }
        return runCatching {
            val key = getOrCreateKey()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            val iv = cipher.iv
            val enc = cipher.doFinal(cleaned.toByteArray(Charsets.UTF_8))
            val encoded = Base64.encodeToString(iv, Base64.NO_WRAP) + ":" +
                Base64.encodeToString(enc, Base64.NO_WRAP)
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putString(KEY_UNLOCK_PIN_ENC, encoded)
                .apply()
            true
        }.getOrDefault(false)
    }

    fun loadUnlockPin(context: Context): String? {
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_UNLOCK_PIN_ENC, null) ?: return null
        val parts = raw.split(":", limit = 2)
        if (parts.size != 2) return null
        return runCatching {
            val iv = Base64.decode(parts[0], Base64.NO_WRAP)
            val enc = Base64.decode(parts[1], Base64.NO_WRAP)
            val key = getOrCreateKey()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
            String(cipher.doFinal(enc), Charsets.UTF_8)
        }.getOrNull()
    }

    fun clearUnlockPin(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .remove(KEY_UNLOCK_PIN_ENC)
            .apply()
    }

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEYSTORE_ALIAS, null) as? SecretKey)?.let { return it }
        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val spec = KeyGenParameterSpec.Builder(
            KEYSTORE_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }
}
