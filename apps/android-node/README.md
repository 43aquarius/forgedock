# ForgeDock Android Node (`apps/android-node`)

Lightweight native Kotlin Android node for ForgeDock Mesh (`/ws/node`), featuring a **dual-engine architecture**:

1. **Shizuku Stealth Engine (Recommended, No Root, Accessibility OFF)**
   - Uses Android 11+ Wireless Debugging + Shizuku (`UID 2000 shell`) via AIDL Binder (`IShizukuControl`).
   - Injects hardware-level touch/swipe/key events via `InputManager.injectInputEvent` (5–15ms) and captures screenshots via `screencap -p` (JPEG downscaled to `max_edge=1280`, streamed directly as MCP `ImageContent`).
   - Because Android AccessibilityService stays **completely OFF**, apps that detect or block accessibility services work normally.
2. **Accessibility Engine (Zero ADB/Shizuku Required)**
   - Exposes structured UI trees (`desktop_snapshot` with `@s...:eN` refs), gesture tap/swipe (`dispatchGesture`), and Android 11+ `takeScreenshot`.

## Build APK Locally
```bash
cd apps/android-node
gradle assembleRelease
# Output: app/build/outputs/apk/release/app-release.apk
```
