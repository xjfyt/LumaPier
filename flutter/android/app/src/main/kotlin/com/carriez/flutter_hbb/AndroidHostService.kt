package com.carriez.flutter_hbb

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.app.Activity
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Path
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.view.ViewConfiguration
import android.view.WindowManager
import androidx.core.app.NotificationManagerCompat

// Separate from MainService: no boot entry point, reusable token, audio or Rust stream.
class AndroidHostService : Service() {
    companion object {
        private const val CHANNEL = "lumapier.screen_sharing"
        private const val NOTIFICATION = 62094
        private const val STOP = "stop_sharing"

        internal fun available(context: Context, control: Boolean): Boolean {
            val lock = context.getSystemService(KEYGUARD_SERVICE) as KeyguardManager
            val power = context.getSystemService(POWER_SERVICE) as PowerManager
            return !MainService.isReady && !MainService.isStart && !lock.isKeyguardLocked &&
                power.isInteractive && (!control || AndroidHostSession.canControl)
        }

        internal fun notificationsEnabled(context: Context): Boolean {
            if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return false
            if (Build.VERSION.SDK_INT >= 26) {
                val manager = context.getSystemService(NOTIFICATION_SERVICE) as NotificationManager
                val channel = manager.getNotificationChannel(CHANNEL)
                if (channel?.importance == NotificationManager.IMPORTANCE_NONE) return false
            }
            return true
        }
    }

    private var owner: AndroidHostSession? = null
    private var capture: AndroidHostCapture? = null
    private val gestures = AndroidHostInput()
    private val main = Handler(Looper.getMainLooper())
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == Intent.ACTION_SCREEN_OFF) owner?.end()
        }
    }

    override fun onCreate() {
        super.onCreate()
        val filter = IntentFilter(Intent.ACTION_SCREEN_OFF)
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(screenOff, filter, RECEIVER_NOT_EXPORTED)
        else registerReceiver(screenOff, filter)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val request = AndroidHostSession.current
        if (intent == null || request == null || request.ticket != intent.getIntExtra("ticket", -1)) {
            if (owner == null) stopSelfResult(startId)
            return START_NOT_STICKY
        }
        if (intent.action == STOP) {
            request.end()
        } else if (owner == null) {
            owner = request
            request.service = this
            try {
                @Suppress("DEPRECATION")
                val grant = intent.getParcelableExtra<Intent>("projection")
                check(grant != null && available(this, request.control) && notificationsEnabled(this))
                foreground(request)
                val manager = getSystemService(MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
                val projection = checkNotNull(manager.getMediaProjection(Activity.RESULT_OK, grant))
                capture = AndroidHostCapture(request, projection, resources.displayMetrics.densityDpi, gestures)
                capture?.start(screenSize())
                main.postDelayed(::checkSharing, 1000)
            } catch (_: RuntimeException) {
                request.end()
            }
        }
        return START_NOT_STICKY
    }

    private fun checkSharing() {
        val session = owner ?: return
        if (!available(this, session.control) || !notificationsEnabled(this)) session.end()
        else main.postDelayed(::checkSharing, 1000)
    }

    @Suppress("DEPRECATION")
    private fun foreground(session: AndroidHostSession) {
        val title = getString(R.string.host_sharing)
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            val manager = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
            manager.createNotificationChannel(NotificationChannel(CHANNEL, title, NotificationManager.IMPORTANCE_LOW))
            Notification.Builder(this, CHANNEL)
        } else {
            Notification.Builder(this)
        }
        val immutable = if (Build.VERSION.SDK_INT >= 23) PendingIntent.FLAG_IMMUTABLE else 0
        val stop = PendingIntent.getService(
            this, session.ticket,
            Intent(this, AndroidHostService::class.java).setAction(STOP)
                .putExtra("ticket", session.ticket),
            immutable
        )
        val open = PendingIntent.getActivity(
            this, session.ticket,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            immutable
        )
        if (Build.VERSION.SDK_INT >= 31) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        val notification = builder.setOngoing(true)
            .setSmallIcon(R.mipmap.ic_stat_logo)
            .setContentTitle(getString(R.string.app_name) + " · " + title)
            .setContentText(getString(if (session.control) R.string.host_controlling else R.string.host_watching))
            .setContentIntent(open)
            .setDeleteIntent(stop)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, getString(R.string.host_stop), stop)
            .build()
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        } else {
            startForeground(NOTIFICATION, notification)
        }
    }

    private fun screenSize() = getScreenSize(getSystemService(WINDOW_SERVICE) as WindowManager)

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // API 34+ supplies the actual selected capture region, even in multi-window mode.
        if (Build.VERSION.SDK_INT < 34) capture?.resize(screenSize())
    }

    internal fun profile(values: Map<*, *>?) {
        values?.let { capture?.profile(it) }
    }

    internal fun input(event: Map<*, *>?) {
        val session = owner ?: return
        if (!session.active || !session.control || event == null || Build.VERSION.SDK_INT < 24) return
        val size = capture?.deliveredSize ?: return
        val command = gestures.command(
            event, size.first, size.second, SystemClock.uptimeMillis(),
            ViewConfiguration.getLongPressTimeout().toLong() + 100
        ) ?: return
        // Avoid binder calls for passive mouse motion. Recheck the physical display
        // and both grants immediately before dispatching a completed action.
        val input = InputService.ctx ?: return session.end()
        if (!available(this, true)) return session.end()
        if (size != screenSize()) return gestures.reset()
        try {
            when (command) {
                AndroidHostInput.Navigation.BACK -> input.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)
                AndroidHostInput.Navigation.HOME -> input.performGlobalAction(AccessibilityService.GLOBAL_ACTION_HOME)
                AndroidHostInput.Navigation.RECENTS -> input.performGlobalAction(AccessibilityService.GLOBAL_ACTION_RECENTS)
                is AndroidHostInput.Stroke -> {
                    val path = Path()
                    command.path.forEachIndexed { i, point ->
                        if (i == 0) path.moveTo(point.x.toFloat(), point.y.toFloat())
                        else path.lineTo(point.x.toFloat(), point.y.toFloat())
                    }
                    val stroke = GestureDescription.StrokeDescription(path, 0, command.duration)
                    input.dispatchGesture(GestureDescription.Builder().addStroke(stroke).build(), null, null)
                }
            }
        } catch (_: RuntimeException) {
            session.end()
        }
    }

    internal fun shutdown() {
        owner = null
        main.removeCallbacksAndMessages(null)
        gestures.reset()
        capture?.close()
        capture = null
        @Suppress("DEPRECATION")
        stopForeground(true)
        stopSelf()
    }

    override fun onDestroy() {
        unregisterReceiver(screenOff)
        owner?.end()
        super.onDestroy()
    }
}
