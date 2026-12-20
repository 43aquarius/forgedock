package com.forgedock.node

import android.content.Context
import android.os.Build

enum class EngineMode {
    AUTO,
    SHIZUKU_ONLY,
    ACCESSIBILITY_ONLY
}

data class NodeSettings(
    val hubUrl: String,
    val nodeId: String,
    val token: String,
    val engineMode: EngineMode
)

object NodeConfig {
    private const val PREFS = "forgedock_node_prefs"

    fun load(context: Context): NodeSettings {
        val sp = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val defaultId = ("android-" + Build.MODEL.lowercase().replace(Regex("[^a-z0-9]+"), "-")).trim('-')
        val modeName = sp.getString("engine_mode", EngineMode.AUTO.name) ?: EngineMode.AUTO.name
        val mode = runCatching { EngineMode.valueOf(modeName) }.getOrDefault(EngineMode.AUTO)
        return NodeSettings(
            hubUrl = sp.getString("hub_url", "wss://dedede.eu.cc/ws/node") ?: "wss://dedede.eu.cc/ws/node",
            nodeId = sp.getString("node_id", defaultId) ?: defaultId,
            token = sp.getString("token", "") ?: "",
            engineMode = mode
        )
    }

    fun save(context: Context, settings: NodeSettings) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("hub_url", settings.hubUrl.trim())
            .putString("node_id", settings.nodeId.trim())
            .putString("token", settings.token.trim())
            .putString("engine_mode", settings.engineMode.name)
            .apply()
    }
}
