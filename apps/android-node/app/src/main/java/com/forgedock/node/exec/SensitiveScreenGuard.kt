package com.forgedock.node.exec

import com.forgedock.node.a11y.ForgeDockAccessibilityService
import org.json.JSONObject

/**
 * Two-tier on-device sensitive-screen guard (0 KB extra dependency).
 *
 * - Page-level hard block: payment/checkout/auth screens or password inputs.
 * - Target-level block: purchase/top-up/auto-renew/destructive actions on target text or row_text.
 * - Strict escape whitelist: only exact self text/desc (never row_text) can bypass as safe cancel/back.
 * - Approval binding: Hub injects __fd_guard_approved_hash bound to the exact frame_hash;
 *   if the screen drifted before retry, rejects with GUARD_APPROVAL_STALE.
 */
object SensitiveScreenGuard {
    const val APPROVED_HASH_KEY = "__fd_guard_approved_hash"
    const val RESUME_STEP_KEY = "__fd_guard_resume_step"
    const val ERROR_PREFIX_BLOCKED = "SENSITIVE_GUARD_BLOCKED:"
    const val ERROR_PREFIX_STALE = "GUARD_APPROVAL_STALE:"

    private val HIGH_RISK_PACKAGE_EXACT = setOf(
        "com.eg.android.AlipayGphone",
        "com.tencent.mm",
        "com.unionpay",
        "com.android.packageinstaller",
        "com.google.android.packageinstaller",
        "com.miui.packageinstaller",
        "com.android.settings",
        "com.android.vending",
        "com.xiaomi.market",
        "com.huawei.appmarket",
        "com.icbc",
        "com.chinamworld.main",
        "com.chinamworld.bocmbci",
        "com.android.bankabc",
        "cmb.pb",
        "com.pingan.paces.ccms",
        "com.spdbccc.app",
        "com.cib.cibmb",
        "com.cebbank.mobile.cemb"
    )

    private val HIGH_RISK_PACKAGE_REGEX = Regex(
        "(?i)(pay|bank|wallet|alipay|unionpay|packageinstaller|permissioncontroller|credential|keychain|securitycenter|authenticator|settings)"
    )

    fun isHighRiskPackage(pkg: String?): Boolean {
        val p = pkg?.trim().orEmpty()
        if (p.isEmpty() || p == "unknown") return false
        if (p in HIGH_RISK_PACKAGE_EXACT) return true
        return HIGH_RISK_PACKAGE_REGEX.containsMatchIn(p)
    }

    val PAGE_REGEX = Regex(
        "输入支付密码|确认支付|立即付款|免密支付|实付款|确认转账|确认卸载|生物验证|指纹支付"
    )

    val TARGET_REGEX = Regex(
        "立即购买|去结算|立即充值|确认充值|自动续费|连续包月|开通会员|永久删除|清空数据"
    )

    private val SAFE_ESCAPE_EXACT = setOf(
        "取消", "关闭", "返回", "暂不开通", "放弃", "以后再说",
        "cancel", "close", "back"
    )

    private val WS_REGEX = Regex("\\s+")

    data class TargetContext(
        val selfText: String = "",
        val selfDesc: String = "",
        val rowText: String = "",
        val isPassword: Boolean = false,
        val targetSummary: String = ""
    )

    private fun normalizeEscapeToken(raw: String): String {
        return WS_REGEX.replace(raw, "").trim().lowercase()
    }

    /**
     * Strict escape check: inspects ONLY target's own text or contentDescription,
     * never row_text, to prevent compound payment labels from bypassing the guard.
     */
    fun isStrictEscape(selfText: String, selfDesc: String): Boolean {
        val t = normalizeEscapeToken(selfText)
        if (t.isNotEmpty() && t in SAFE_ESCAPE_EXACT) return true
        val d = normalizeEscapeToken(selfDesc)
        if (d.isNotEmpty() && d in SAFE_ESCAPE_EXACT) return true
        return false
    }

    fun checkOrThrow(
        svc: ForgeDockAccessibilityService?,
        screenW: Int,
        screenH: Int,
        args: JSONObject,
        target: TargetContext,
        isLockscreen: Boolean = false,
        displayId: Int = 0
    ) {
        if (svc == null || isLockscreen) return
        if (isStrictEscape(target.selfText, target.selfDesc)) return

        val page = svc.inspectPageSensitivity(screenW, screenH, PAGE_REGEX, displayId)

        var tier: String? = null
        var matchedRule: String? = null

        when {
            target.isPassword -> {
                tier = "page"
                matchedRule = "password_field"
            }
            page.hasFocusedPassword -> {
                tier = "page"
                matchedRule = "focused_password_field"
            }
            !page.matchedPageRule.isNullOrEmpty() -> {
                tier = "page"
                matchedRule = "page:${page.matchedPageRule}"
            }
            else -> {
                val targetHaystack = listOf(target.selfText, target.selfDesc, target.rowText)
                    .filter { it.isNotBlank() }
                    .joinToString(" | ")
                val m = if (targetHaystack.isNotEmpty()) TARGET_REGEX.find(targetHaystack) else null
                if (m != null) {
                    tier = "target"
                    matchedRule = "target:${m.value}"
                }
            }
        }

        if (tier == null || matchedRule == null) return

        val approvedHash = args.optString(APPROVED_HASH_KEY, "").trim()
        if (approvedHash.isNotEmpty() && approvedHash == page.frameHash) {
            return
        }

        val summary = target.targetSummary
            .ifBlank { target.selfText.ifBlank { target.selfDesc } }
            .take(120)

        val payload = JSONObject().apply {
            put("code", if (approvedHash.isNotEmpty()) "guard_approval_stale" else "SENSITIVE_GUARD_BLOCKED")
            put("frame_hash", page.frameHash)
            put("package", page.packageName)
            put("guard_tier", tier)
            put("matched_rule", matchedRule)
            put("target_summary", summary)
            if (displayId > 0) {
                put("display_id", displayId)
            }
            if (approvedHash.isNotEmpty()) {
                put("approved_hash", approvedHash)
            }
        }

        val prefix = if (approvedHash.isNotEmpty()) ERROR_PREFIX_STALE else ERROR_PREFIX_BLOCKED
        throw IllegalStateException(prefix + payload.toString())
    }
}
