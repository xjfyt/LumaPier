package com.carriez.flutter_hbb

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.provider.Settings
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

// Owned only by the main looper. Nothing survives a process or Flutter activity restart.
internal class AndroidHostSession(
    val sid: String,
    val control: Boolean,
    val channel: MethodChannel,
    private var reply: MethodChannel.Result?
) {
    companion object {
        var current: AndroidHostSession? = null
            private set

        val canControl get() = Build.VERSION.SDK_INT >= 24 && InputService.isOpen
        private var nextTicket = 0
    }

    // Never let the result of a cancelled system dialog authorize a later request.
    val ticket = 0x6000 + (nextTicket++ and 0xfff)
    var service: AndroidHostService? = null
    val active get() = current === this && reply == null

    init {
        current = this
    }

    fun ready() {
        val pending = reply ?: return
        reply = null
        pending.success(true)
    }

    fun end() {
        if (current !== this) return
        current = null
        service?.shutdown()
        service = null
        val pending = reply
        reply = null
        if (pending != null) pending.success(false)
        else channel.invokeMethod("stopped", mapOf("sid" to sid))
    }
}

internal class AndroidHostChannel(private val activity: Activity, messenger: BinaryMessenger) {
    private val channel = MethodChannel(messenger, "lumapier/android_host")
    private val session get() = AndroidHostSession.current?.takeIf { it.channel === channel }

    init {
        channel.setMethodCallHandler { call, result ->
            val args = call.arguments as? Map<*, *>
            val sid = args?.get("sid") as? String
            val owner = session?.takeIf { it.sid == sid }
            when (call.method) {
                "isControlEnabled" -> result.success(AndroidHostSession.canControl)
                "openControlSettings" -> {
                    startAction(activity, Settings.ACTION_ACCESSIBILITY_SETTINGS)
                    result.success(null)
                }
                "start" -> {
                    val control = args?.get("control") as? Boolean
                    if (AndroidHostSession.current != null || sid.isNullOrBlank() || control == null ||
                        !activity.hasWindowFocus() || !AndroidHostService.available(activity, control)) {
                        result.success(false)
                    } else {
                        val request = AndroidHostSession(sid, control, channel, result)
                        try {
                            if (Build.VERSION.SDK_INT >= 33 &&
                                activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
                                    PackageManager.PERMISSION_GRANTED) {
                                activity.requestPermissions(
                                    arrayOf(Manifest.permission.POST_NOTIFICATIONS), request.ticket
                                )
                            } else {
                                requestProjection(request)
                            }
                        } catch (_: RuntimeException) {
                            request.end()
                        }
                    }
                }
                "profile", "input" -> {
                    if (owner?.active == true) {
                        if (call.method == "profile") {
                            owner.service?.profile(args?.get("profile") as? Map<*, *>)
                        } else if (owner.control) {
                            owner.service?.input(args?.get("event") as? Map<*, *>)
                        }
                    }
                    result.success(null)
                }
                "stop" -> {
                    owner?.end()
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    fun onPermissionResult(code: Int, grants: IntArray): Boolean {
        val request = session?.takeIf { it.ticket == code } ?: return false
        if (grants.singleOrNull() == PackageManager.PERMISSION_GRANTED) {
            requestProjection(request)
        } else {
            request.end()
        }
        return true
    }

    private fun requestProjection(request: AndroidHostSession) {
        try {
            if (!AndroidHostService.notificationsEnabled(activity)) return request.end()
            val manager = activity.getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
            // A single app surface cannot be mapped to device-wide touch coordinates.
            val intent = if (request.control && Build.VERSION.SDK_INT >= 34) {
                manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
            } else {
                manager.createScreenCaptureIntent()
            }
            activity.startActivityForResult(intent, request.ticket)
        } catch (_: RuntimeException) {
            request.end()
        }
    }

    fun onActivityResult(code: Int, result: Int, data: Intent?): Boolean {
        val request = session?.takeIf { it.ticket == code } ?: return false
        if (result != Activity.RESULT_OK || data == null) {
            request.end()
            return true
        }
        val intent = Intent(activity, AndroidHostService::class.java)
            .putExtra("ticket", request.ticket)
            .putExtra("projection", data)
        try {
            // Only the foreground activity may launch it. If the invitation is cancelled
            // in transit the service must be able to exit before promoting itself.
            if (activity.startService(intent) == null) request.end()
        } catch (_: RuntimeException) {
            request.end()
        }
        return true
    }

    fun close() {
        session?.end()
        channel.setMethodCallHandler(null)
    }
}
