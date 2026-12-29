package com.carriez.flutter_hbb

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.Image
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.math.roundToInt

internal class AndroidHostProfile(values: Map<*, *> = emptyMap<Any, Any>()) {
    private val height = (values["height"] as? Int ?: 720).coerceIn(540, 900)
    val quality = (values["quality"] as? Int ?: 72).coerceIn(30, 95)
    private val fps = (values["fps"] as? Int ?: 15).coerceIn(5, 15)
    private val mbps = (values["mbps"] as? Int ?: 0).coerceIn(0, 100)

    fun dimensions(width: Int, height: Int): Pair<Int, Int> {
        val scale = minOf(
            1.0, this.height.toDouble() / minOf(width, height),
            this.height * 16.0 / 9 / maxOf(width, height)
        )
        return maxOf(1, (width * scale).roundToInt()) to maxOf(1, (height * scale).roundToInt())
    }

    fun interval(bytes: Int): Long {
        val bandwidth = if (mbps == 0) 0L else (bytes * 8L + mbps * 1000 - 1) / (mbps * 1000)
        return maxOf((1000L + fps - 1) / fps, bandwidth)
    }
}

internal class AndroidHostCapture(
    private val session: AndroidHostSession,
    private val projection: MediaProjection,
    private val dpi: Int,
    private val gestures: AndroidHostInput
) {
    private val main = Handler(Looper.getMainLooper())
    private val thread = HandlerThread("LumaPier screen").apply { start() }
    private val worker = Handler(thread.looper)
    @Volatile private var closed = false
    private var requestedSize: Pair<Int, Int>? = null
    var deliveredSize: Pair<Int, Int>? = null
        private set

    private val callback = object : MediaProjection.Callback() {
        override fun onStop() = session.end()

        override fun onCapturedContentResize(width: Int, height: Int) = resize(width to height)

        override fun onCapturedContentVisibilityChanged(isVisible: Boolean) {
            if (!isVisible && session.control) session.end()
        }
    }

    fun start(size: Pair<Int, Int>) {
        projection.registerCallback(callback, main)
        resize(size)
    }

    fun resize(size: Pair<Int, Int>) {
        if (closed || requestedSize == size) return
        gestures.reset()
        deliveredSize = null
        requestedSize = size
        worker.post { guarded { configure(size) } }
    }

    fun profile(values: Map<*, *>) {
        worker.post {
            settings = AndroidHostProfile(values)
            guarded { configure(sourceSize) }
        }
    }

    // The worker owns every display, image and encoding buffer. A slow receiver
    // can hold one JPEG in Flutter and one latest unencoded image here.
    private var settings = AndroidHostProfile()
    private lateinit var sourceSize: Pair<Int, Int>
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var pixels: Bitmap? = null
    private var packed: ByteBuffer? = null
    private var queued: Image? = null
    private val output = ByteArrayOutputStream()
    private var previous: ByteArray? = null
    private var awaiting = false
    private var nextAt = 0L
    private var repeatAt = 0L
    private val tick = Runnable { guarded { sendLatest() } }
    private val timeout = Runnable { session.end() }

    private inline fun guarded(block: () -> Unit) {
        if (closed) return
        try {
            block()
        } catch (_: RuntimeException) {
            main.post { session.end() }
        }
    }

    @SuppressLint("WrongConstant")
    private fun configure(size: Pair<Int, Int>) {
        require(size.first > 0 && size.second > 0)
        val (width, height) = settings.dimensions(size.first, size.second)
        if (reader?.width == width && reader?.height == height && sourceSize === size) return
        sourceSize = size
        display?.surface = null
        releaseReader()
        val next = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 3)
        reader = next
        pixels = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        next.setOnImageAvailableListener({ source ->
            if (source !== reader) return@setOnImageAvailableListener
            guarded {
                val latest = source.acquireLatestImage() ?: return@guarded
                val old = queued
                queued = latest
                old?.close()
                if (old == null) schedule()
            }
        }, worker)

        val current = display
        if (current == null) {
            // Android 14+ grants exactly one createVirtualDisplay per consent.
            display = checkNotNull(projection.createVirtualDisplay(
                "LumaPier", width, height, dpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                next.surface, null, worker
            ))
            main.post { if (!closed) session.ready() }
        } else {
            current.resize(width, height, dpi)
            current.surface = next.surface
        }
    }

    private fun schedule() {
        if (closed || awaiting) return
        worker.removeCallbacks(tick)
        if (queued != null || previous != null) {
            val at = if (queued == null) maxOf(repeatAt, nextAt) else nextAt
            worker.postAtTime(tick, at)
        }
    }

    private fun sendLatest() {
        val image = queued
        queued = null
        val jpeg = image?.use { encode(it) } ?: previous ?: return
        val now = SystemClock.uptimeMillis()
        nextAt = now + settings.interval(jpeg.size)
        if (now < repeatAt && jpeg.contentEquals(previous)) return schedule()
        previous = jpeg
        repeatAt = now + 3500
        awaiting = true
        val size = sourceSize
        main.post {
            if (closed || !session.active) return@post
            val result = object : MethodChannel.Result {
                override fun success(result: Any?) {
                    main.removeCallbacks(timeout)
                    if (closed) return
                    val accepted = result == true
                    if (requestedSize === size) {
                        deliveredSize = if (accepted) size else null
                        if (!accepted) gestures.reset()
                    }
                    worker.post {
                        awaiting = false
                        // Signalling or LAN negotiation may still be in progress.
                        if (!accepted && sourceSize === size) {
                            repeatAt = SystemClock.uptimeMillis() + 250
                            nextAt = repeatAt
                        }
                        schedule()
                    }
                }

                override fun error(code: String, message: String?, details: Any?) = session.end()
                override fun notImplemented() = session.end()
            }
            if (requestedSize !== size) return@post result.success(null)
            main.postDelayed(timeout, 10000)
            session.channel.invokeMethod("frame", mapOf("sid" to session.sid, "jpeg" to jpeg), result)
        }
    }

    private fun encode(image: Image): ByteArray {
        val bitmap = checkNotNull(pixels)
        val plane = image.planes.single()
        check(plane.pixelStride == 4)
        val buffer = plane.buffer
        val rowBytes = bitmap.width * 4
        if (plane.rowStride == rowBytes) {
            bitmap.copyPixelsFromBuffer(buffer)
        } else {
            // Some devices omit padding after the last row. Copy only visible pixels.
            val tight = packed ?: ByteBuffer.allocateDirect(rowBytes * bitmap.height).also { packed = it }
            tight.clear()
            for (y in 0 until bitmap.height) {
                val offset = y * plane.rowStride
                buffer.limit(offset + rowBytes)
                buffer.position(offset)
                tight.put(buffer)
            }
            tight.flip()
            bitmap.copyPixelsFromBuffer(tight)
        }
        var quality = settings.quality
        while (true) {
            output.reset()
            check(bitmap.compress(Bitmap.CompressFormat.JPEG, quality, output))
            if (output.size() <= 1024 * 1024) return output.toByteArray()
            check(quality > 25)
            quality = maxOf(25, quality / 2)
        }
    }

    private fun releaseReader() {
        worker.removeCallbacks(tick)
        queued?.close()
        queued = null
        reader?.close()
        reader = null
        pixels?.recycle()
        pixels = null
        previous = null
        packed = null
        nextAt = 0
    }

    fun close() {
        closed = true
        main.removeCallbacks(timeout)
        worker.post {
            display?.release()
            releaseReader()
            thread.quitSafely()
        }
        try {
            projection.unregisterCallback(callback)
            projection.stop()
        } catch (_: RuntimeException) {
            // The system may have revoked the projection already.
        }
    }
}
