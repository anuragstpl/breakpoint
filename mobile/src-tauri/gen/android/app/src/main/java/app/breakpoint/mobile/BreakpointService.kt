package app.breakpoint.mobile

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Intent
import android.graphics.Path
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject

/**
 * Breakpoint's accessibility service: reads the controls on screen as a numbered list and taps, types and
 * scrolls on them. It does nothing by itself; the app calls it while running a request the user made.
 */
class BreakpointService : AccessibilityService() {
    companion object {
        @Volatile
        var instance: BreakpointService? = null
    }

    /** The elements of the last screen read, by number. */
    private val nodes = HashMap<Int, AccessibilityNodeInfo>()

    override fun onServiceConnected() {
        instance = this
    }

    override fun onUnbind(intent: Intent?): Boolean {
        instance = null
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        instance = null
        super.onDestroy()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {}

    override fun onInterrupt() {}

    fun screen(): JSObject {
        nodes.clear()
        val out = JSObject()
        val list = JSArray()
        val root = rootInActiveWindow
        val metrics = resources.displayMetrics
        out.put("w", metrics.widthPixels)
        out.put("h", metrics.heightPixels)
        out.put("app", root?.packageName?.toString() ?: "")
        var next = 1
        fun walk(n: AccessibilityNodeInfo?, depth: Int) {
            if (n == null || depth > 40 || next > 400) return
            if (!n.isVisibleToUser) return
            val text = n.text?.toString()?.trim().orEmpty()
            val desc = n.contentDescription?.toString()?.trim().orEmpty()
            val hint = if (Build.VERSION.SDK_INT >= 26) n.hintText?.toString()?.trim().orEmpty() else ""
            val useful = text.isNotEmpty() || desc.isNotEmpty() || n.isClickable || n.isEditable || n.isScrollable || n.isCheckable
            if (useful) {
                val id = next++
                nodes[id] = n
                val e = JSObject()
                e.put("id", id)
                e.put("cls", n.className?.toString()?.substringAfterLast('.') ?: "View")
                if (text.isNotEmpty()) e.put("text", if (n.isPassword) "••••" else text.take(200))
                if (desc.isNotEmpty()) e.put("desc", desc.take(200))
                if (hint.isNotEmpty()) e.put("hint", hint.take(80))
                if (n.isClickable || n.isLongClickable) e.put("click", true)
                if (n.isEditable) e.put("edit", true)
                if (n.isScrollable) e.put("scroll", true)
                if (n.isFocused) e.put("focus", true)
                if (n.isSelected) e.put("selected", true)
                if (n.isCheckable) e.put("check", n.isChecked)
                val r = Rect()
                n.getBoundsInScreen(r)
                e.put("b", JSArray().apply { put(r.left); put(r.top); put(r.right); put(r.bottom) })
                list.put(e)
            }
            for (i in 0 until n.childCount) walk(n.getChild(i), depth + 1)
        }
        walk(root, 0)
        out.put("elements", list)
        return out
    }

    private fun node(id: Int): AccessibilityNodeInfo =
        nodes[id] ?: throw IllegalArgumentException("There is no element $id on the last screen read. Read the screen again.")

    private fun center(n: AccessibilityNodeInfo): Pair<Float, Float> {
        val r = Rect()
        n.getBoundsInScreen(r)
        return Pair(r.exactCenterX(), r.exactCenterY())
    }

    private fun gesture(path: Path, duration: Long) {
        val g = GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, duration)).build()
        dispatchGesture(g, null, null)
    }

    fun tapAt(x: Float, y: Float, long: Boolean = false) {
        gesture(Path().apply { moveTo(x, y) }, if (long) 700 else 60)
    }

    fun tap(id: Int, long: Boolean = false): String {
        val n = node(id)
        var target: AccessibilityNodeInfo? = n
        val action = if (long) AccessibilityNodeInfo.ACTION_LONG_CLICK else AccessibilityNodeInfo.ACTION_CLICK
        while (target != null && !(if (long) target.isLongClickable else target.isClickable)) target = target.parent
        if (target != null && target.performAction(action)) return "Tapped."
        val (x, y) = center(n)
        tapAt(x, y, long)
        return "Tapped at its position."
    }

    fun type(text: String, id: Int?): String {
        val n = if (id != null && id > 0) node(id) else rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
            ?: throw IllegalStateException("No text field is focused. Tap one first or name its element.")
        if (!n.isFocused) n.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        val args = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
        if (!n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)) throw IllegalStateException("That field doesn't accept text.")
        return "Typed."
    }

    /** The keyboard's enter / search / send key. */
    fun submit(id: Int?): Boolean {
        if (Build.VERSION.SDK_INT < 30) return false
        val n = if (id != null && id > 0) nodes[id] else rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        return n?.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id) ?: false
    }

    fun scroll(direction: String, id: Int?): String {
        var n: AccessibilityNodeInfo? = if (id != null && id > 0) node(id) else null
        while (n != null && !n.isScrollable) n = n.parent
        if (n == null) n = nodes.values.firstOrNull { it.isScrollable }
        val forward = direction == "down" || direction == "right"
        if (n != null) {
            val action = if (forward) AccessibilityNodeInfo.ACTION_SCROLL_FORWARD else AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD
            if (n.performAction(action)) return "Scrolled $direction."
        }
        // No scrollable control: swipe across the middle of the screen.
        val m = resources.displayMetrics
        val (w, h) = Pair(m.widthPixels.toFloat(), m.heightPixels.toFloat())
        val p = Path()
        when (direction) {
            "down" -> { p.moveTo(w / 2, h * 0.72f); p.lineTo(w / 2, h * 0.28f) }
            "up" -> { p.moveTo(w / 2, h * 0.28f); p.lineTo(w / 2, h * 0.72f) }
            "right" -> { p.moveTo(w * 0.8f, h / 2); p.lineTo(w * 0.2f, h / 2) }
            else -> { p.moveTo(w * 0.2f, h / 2); p.lineTo(w * 0.8f, h / 2) }
        }
        gesture(p, 350)
        return "Swiped $direction."
    }

    fun press(key: String): String {
        val action = when (key) {
            "back" -> GLOBAL_ACTION_BACK
            "home" -> GLOBAL_ACTION_HOME
            "recents" -> GLOBAL_ACTION_RECENTS
            "notifications" -> GLOBAL_ACTION_NOTIFICATIONS
            "quick_settings" -> GLOBAL_ACTION_QUICK_SETTINGS
            else -> throw IllegalArgumentException("Unknown key $key.")
        }
        performGlobalAction(action)
        return "Pressed $key."
    }
}
