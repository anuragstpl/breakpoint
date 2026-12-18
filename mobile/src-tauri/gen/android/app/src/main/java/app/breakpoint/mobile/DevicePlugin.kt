package app.breakpoint.mobile

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.text.TextUtils
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class ActArgs {
    var kind: String = ""
    var element: Int? = null
    var x: Double? = null
    var y: Double? = null
    var text: String? = null
    var submit: Boolean? = null
    var direction: String? = null
    var key: String? = null
    var name: String? = null
}

/** The bridge from Breakpoint's Rust code to Android: screen control and the settings pages it needs. */
@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {

    private fun serviceOn(): Boolean {
        if (BreakpointService.instance != null) return true
        val enabled = Settings.Secure.getString(activity.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: return false
        val me = ComponentName(activity, BreakpointService::class.java).flattenToString()
        val split = TextUtils.SimpleStringSplitter(':')
        split.setString(enabled)
        return split.any { it.equals(me, ignoreCase = true) } && BreakpointService.instance != null
    }

    @Command
    fun status(invoke: Invoke) {
        val r = JSObject()
        r.put("accessibility", serviceOn())
        invoke.resolve(r)
    }

    @Command
    fun openAccessibilitySettings(invoke: Invoke) {
        activity.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        invoke.resolve()
    }

    @Command
    fun openAppSettings(invoke: Invoke) {
        val i = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null))
        activity.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        invoke.resolve()
    }

    @Command
    fun screen(invoke: Invoke) {
        val s = BreakpointService.instance ?: return invoke.reject("Screen control is off. Turn on Breakpoint in Settings → Accessibility.")
        try {
            invoke.resolve(s.screen())
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Couldn't read the screen.")
        }
    }

    @Command
    fun act(invoke: Invoke) {
        val a = invoke.parseArgs(ActArgs::class.java)
        try {
            val message = if (a.kind == "open_app") {
                openApp(a.name ?: "")
            } else {
                val s = BreakpointService.instance ?: return invoke.reject("Screen control is off. Turn on Breakpoint in Settings → Accessibility.")
                when (a.kind) {
                    "tap", "long_press" -> {
                        val long = a.kind == "long_press"
                        val el = a.element
                        if (el != null && el > 0) s.tap(el, long)
                        else if (a.x != null && a.y != null) { s.tapAt(a.x!!.toFloat(), a.y!!.toFloat(), long); "Tapped." }
                        else throw IllegalArgumentException("Say which element to tap.")
                    }
                    "type_text" -> {
                        var m = s.type(a.text ?: "", a.element)
                        if (a.submit == true) m += if (s.submit(a.element)) " Pressed enter." else " The keyboard has no enter action here: tap the send or search button."
                        m
                    }
                    "scroll" -> s.scroll(a.direction ?: "down", a.element)
                    "press" -> s.press(a.key ?: "back")
                    else -> throw IllegalArgumentException("Unknown action ${a.kind}.")
                }
            }
            val r = JSObject()
            r.put("message", message)
            invoke.resolve(r)
        } catch (e: Exception) {
            invoke.reject(e.message ?: "That didn't work.")
        }
    }

    /** Open the installed app whose name matches best. */
    private fun openApp(name: String): String {
        val pm = activity.packageManager
        val q = name.trim().lowercase()
        if (q.isEmpty()) throw IllegalArgumentException("Which app?")
        val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val apps = pm.queryIntentActivities(launcher, 0).map { Pair(it.loadLabel(pm).toString(), it.activityInfo.packageName) }
        val best = apps.firstOrNull { it.first.lowercase() == q }
            ?: apps.firstOrNull { it.first.lowercase().startsWith(q) }
            ?: apps.firstOrNull { it.first.lowercase().contains(q) }
            ?: apps.firstOrNull { it.second.lowercase().contains(q.replace(" ", "")) }
            ?: throw IllegalArgumentException("No app called “$name” is installed. Apps: " + apps.map { it.first }.sorted().take(60).joinToString(", "))
        val intent = pm.getLaunchIntentForPackage(best.second) ?: throw IllegalStateException("${best.first} can't be opened.")
        activity.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        return "Opened ${best.first}."
    }
}
