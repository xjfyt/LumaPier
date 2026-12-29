package com.carriez.flutter_hbb

import kotlin.math.roundToInt

// Buffer only the current contact. A disconnect, release or rotation can discard it
// without injecting a tap, leaving a pressed finger, or touching the legacy host.
internal class AndroidHostInput {
    sealed interface Command
    enum class Navigation : Command { BACK, HOME, RECENTS }
    data class Point(val x: Int, val y: Int)
    data class Stroke(val path: List<Point>, val duration: Long) : Command

    private var button: Int? = null
    private var pressedAt = 0L
    private val points = mutableListOf<Point>()

    fun reset() {
        button = null
        points.clear()
    }

    fun command(
        event: Map<*, *>, width: Int, height: Int, now: Long, longPress: Long
    ): Command? {
        val kind = event["kind"]
        if (kind == "release") {
            reset()
            return null
        }
        if (kind == "key") {
            if (event["down"] != true) return null
            val action = when (event["key"]) {
                "escape" -> Navigation.BACK
                "home" -> Navigation.HOME
                "end" -> Navigation.RECENTS
                else -> return null
            }
            reset()
            return action
        }

        fun axis(value: Any?, size: Int): Int? {
            if (size <= 0 || value !is Int || value !in 0..65535) return null
            return (value * (size - 1.0) / 65535).roundToInt()
        }

        val x = axis(event["x"], width) ?: return null
        val y = axis(event["y"], height) ?: return null
        val point = Point(x, y)
        when (kind) {
            "move" -> if (button == 0 && point != points.last() && points.size < 64) {
                points.add(point)
            }
            "button" -> {
                val index = event["button"] as? Int ?: return null
                if (index !in 0..2) return null
                if (event["down"] == true && button == null) {
                    button = index
                    pressedAt = now
                    points.add(point)
                } else if (event["down"] == false && button == index) {
                    if (points.last() != point) points.add(point)
                    val command = when (index) {
                        0 -> Stroke(points.toList(), (now - pressedAt).coerceIn(1, 750))
                        1 -> Stroke(listOf(point), longPress)
                        else -> Navigation.BACK
                    }
                    reset()
                    return command
                }
            }
            "scroll" -> {
                val ticks = event["delta"] as? Int ?: return null
                if (button != null || ticks !in -10..10 || ticks == 0) return null
                val travel = (height * 0.1 * ticks).roundToInt().coerceIn(-height / 2, height / 2)
                val start = y.coerceIn(maxOf(0, -travel), minOf(height - 1, height - 1 - travel))
                if (travel != 0) return Stroke(listOf(Point(x, start), Point(x, start + travel)), 100)
            }
        }
        return null
    }
}
