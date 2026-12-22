// VideoToolbox sessions are owned by one worker thread per direction.
// One call submits one access unit. Any failure retires the session in Rust.
#import <Foundation/Foundation.h>
#import <VideoToolbox/VideoToolbox.h>
#import <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { LP_MAX_PACKET = 1024 * 1024 };
static const OSType nv12 = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;

static bool valid_size(uint32_t w, uint32_t h) {
    return w >= 64 && h >= 64 && w <= 4096 && h <= 4096 &&
           !((w | h) & 1) && w * h <= 3840 * 2160;
}

static NSDictionary *attributes(void) {
    return @{
        (__bridge NSString *)kCVPixelBufferPixelFormatTypeKey: @(nv12),
        (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{}
    };
}

// A 1080-row desktop may use 1088 coded rows. Only allow right/bottom
// padding to a macroblock boundary after checking the SPS clean aperture.
static bool aligned_size(size_t actual, size_t visible) {
    return actual == visible || actual == ((visible + 15) & ~(size_t)15);
}

// Exactly one of src/dst is non-null. Only the visible bytes of each plane
// cross the FFI, even if the IOSurface is padded to a larger alignment.
static bool pixels(CVPixelBufferRef frame, size_t w, size_t h,
                   const uint8_t *src, uint8_t *dst) {
    if (!frame || CVPixelBufferGetPixelFormatType(frame) != nv12 ||
        CVPixelBufferGetPlaneCount(frame) != 2) return false;
    size_t width = CVPixelBufferGetWidth(frame), height = CVPixelBufferGetHeight(frame);
    if (src && (width != w || height != h)) return false;
    if (dst && (!aligned_size(width, w) || !aligned_size(height, h))) return false;
    CVPixelBufferLockFlags flags = dst ? kCVPixelBufferLock_ReadOnly : 0;
    if (CVPixelBufferLockBaseAddress(frame, flags) != kCVReturnSuccess) return false;
    bool ok = true;
    for (size_t plane = 0; plane < 2; ++plane) {
        uint8_t *base = CVPixelBufferGetBaseAddressOfPlane(frame, plane);
        size_t pitch = CVPixelBufferGetBytesPerRowOfPlane(frame, plane);
        size_t rows = h >> plane;
        if (!base || pitch < w || CVPixelBufferGetHeightOfPlane(frame, plane) < rows) {
            ok = false;
            break;
        }
        if (pitch == w) {
            size_t offset = plane * h * w;
            if (src) memcpy(base, src + offset, rows * w);
            else memcpy(dst + offset, base, rows * w);
            continue;
        }
        for (size_t y = 0; y < rows; ++y) {
            size_t offset = (plane * h + y) * w;
            if (src) memcpy(base + y * pitch, src + offset, w);
            else memcpy(dst + offset, base + y * pitch, w);
        }
    }
    return CVPixelBufferUnlockBaseAddress(frame, flags) == kCVReturnSuccess && ok;
}

typedef struct {
    VTCompressionSessionRef session;
    uint32_t w, h, fps;
    int64_t index;
    bool need_idr;
} Encoder;

void lp_enc_free(void *ctx) {
    Encoder *e = ctx;
    if (e && e->session) {
        VTCompressionSessionInvalidate(e->session);
        CFRelease(e->session);
    }
    free(e);
}

static bool start_encoder(Encoder *e, uint32_t bps, bool low_latency) {
    NSMutableDictionary *spec = [@{
        (__bridge NSString *)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: @YES
    } mutableCopy];
    if (low_latency) {
        if (@available(macOS 11.3, *)) {
            spec[(__bridge NSString *)kVTVideoEncoderSpecification_EnableLowLatencyRateControl] = @YES;
        } else return false;
    }
    VTCompressionSessionRef session = NULL;
    if (VTCompressionSessionCreate(NULL, e->w, e->h, kCMVideoCodecType_H264,
            (__bridge CFDictionaryRef)spec, (__bridge CFDictionaryRef)attributes(),
            NULL, NULL, NULL, &session) != noErr) return false;
    // Low-latency mode already disables reordering. On earlier hardware
    // explicitly disallow B pictures and request immediate frame output.
    if (VTSessionSetProperty(session, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue) ||
        (!low_latency && VTSessionSetProperty(session,
            kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse)) ||
        VTSessionSetProperty(session, kVTCompressionPropertyKey_ExpectedFrameRate,
            (__bridge CFNumberRef)@(e->fps)) ||
        VTSessionSetProperty(session, kVTCompressionPropertyKey_AverageBitRate,
            (__bridge CFNumberRef)@(bps))) {
        VTCompressionSessionInvalidate(session);
        CFRelease(session);
        return false;
    }
    if (!low_latency) {
        VTSessionSetProperty(session, kVTCompressionPropertyKey_MaxFrameDelayCount,
                             (__bridge CFNumberRef)@0);
        // DataRateLimits uses bytes per decode-time window, not bits/s.
        // Allow 1.5x the target for half a second. Low-latency rate control
        // manages its own buffer; other drivers may reject this optional hint.
        uint32_t burst = (uint32_t)(((uint64_t)bps * 3 + 31) / 32);
        NSArray *limits = @[@(burst), @0.5];
        VTSessionSetProperty(session, kVTCompressionPropertyKey_DataRateLimits,
                             (__bridge CFArrayRef)limits);
    }
    // Bound periodic refresh cost while retaining explicit repair IDRs.
    VTSessionSetProperty(session, kVTCompressionPropertyKey_MaxKeyFrameInterval,
                         (__bridge CFNumberRef)@(e->fps * 30));
    VTSessionSetProperty(session, kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration,
                         (__bridge CFNumberRef)@30.0);
    VTSessionSetProperty(session, kVTCompressionPropertyKey_YCbCrMatrix,
                         kCVImageBufferYCbCrMatrix_ITU_R_709_2);
    VTSessionSetProperty(session, kVTCompressionPropertyKey_ColorPrimaries,
                         kCVImageBufferColorPrimaries_ITU_R_709_2);
    VTSessionSetProperty(session, kVTCompressionPropertyKey_TransferFunction,
                         kCVImageBufferTransferFunction_ITU_R_709_2);
    if (VTCompressionSessionPrepareToEncodeFrames(session) != noErr) {
        VTCompressionSessionInvalidate(session);
        CFRelease(session);
        return false;
    }
    e->session = session;
    return true;
}

void *lp_enc_new(uint32_t w, uint32_t h, uint32_t fps, uint32_t bps) {
    @autoreleasepool {
        if (!valid_size(w, h) || !fps || fps > 240 || !bps) return NULL;
        Encoder *e = calloc(1, sizeof(*e));
        if (!e) return NULL;
        e->w = w;
        e->h = h;
        e->fps = fps;
        if (start_encoder(e, bps, true) || start_encoder(e, bps, false)) return e;
        lp_enc_free(e);
        return NULL;
    }
}

// AVCC stores big-endian sizes. Prefix each IDR with the session parameter
// sets so a receiver can start without any earlier out-of-band state.
static int32_t annex_b(CMSampleBufferRef sample, bool need_idr, uint8_t *out, size_t cap) {
    if (!sample || !CMSampleBufferDataIsReady(sample)) return 0;
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
    CMFormatDescriptionRef format = CMSampleBufferGetFormatDescription(sample);
    if (!block || !format) return 0;
    size_t length = CMBlockBufferGetDataLength(block);
    size_t sets = 0, written = 0;
    int prefix = 0;
    if (!length || length > cap ||
        CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, 0, NULL, NULL,
            &sets, &prefix) || sets < 2 || sets > 32 ||
        (prefix != 1 && prefix != 2 && prefix != 4)) return 0;
    static const uint8_t start[4] = {0, 0, 0, 1};
    bool idr = false, picture = false;
    for (size_t pos = 0; pos < length;) {
        uint8_t bytes[5];
        if (length - pos <= (size_t)prefix ||
            CMBlockBufferCopyDataBytes(block, pos, prefix + 1, bytes)) return 0;
        size_t n = 0;
        for (int i = 0; i < prefix; ++i) n = (n << 8) | bytes[i];
        pos += prefix;
        if (!n || n > length - pos) return 0;
        unsigned type = bytes[prefix] & 31;
        if (type == 5 && !idr) {
            for (size_t j = 0; j < sets; ++j) {
                const uint8_t *data = NULL;
                size_t size = 0;
                if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, j,
                        &data, &size, NULL, NULL) || !data || !size ||
                    cap - written < 4 || size > cap - written - 4) return 0;
                memcpy(out + written, start, 4);
                memcpy(out + written + 4, data, size);
                written += 4 + size;
            }
            idr = true;
        }
        picture |= type == 1 || type == 5;
        if (cap - written < 4 || n > cap - written - 4) return 0;
        memcpy(out + written, start, 4);
        if (CMBlockBufferCopyDataBytes(block, pos, n, out + written + 4)) return 0;
        written += 4 + n;
        pos += n;
    }
    return picture && (!need_idr || idr) ? (int32_t)written : 0;
}

int32_t lp_enc_request_idr(void *ctx) {
    Encoder *e = ctx;
    if (!e || !e->session) return 0;
    e->need_idr = true;
    return 1;
}

int32_t lp_enc_frame(void *ctx, const uint8_t *src, uint32_t size,
                     uint8_t *out, uint32_t cap) {
    @autoreleasepool {
        Encoder *e = ctx;
        if (!e || !src || !out || !cap || size != e->w * e->h * 3 / 2) return 0;
        CVPixelBufferPoolRef pool = VTCompressionSessionGetPixelBufferPool(e->session);
        CVPixelBufferRef frame = NULL;
        if (!pool || CVPixelBufferPoolCreatePixelBuffer(NULL, pool, &frame)) return 0;
        if (!pixels(frame, e->w, e->h, src, NULL)) {
            CVPixelBufferRelease(frame);
            return 0;
        }
        bool first = e->index == 0;
        bool need_idr = first || e->need_idr;
        e->need_idr = false;
        NSDictionary *options = need_idr ? @{
            (__bridge NSString *)kVTEncodeFrameOptionKey_ForceKeyFrame: @YES
        } : nil;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block id result = nil;
        // Only retain the sample in the callback. No Rust buffers or raw
        // pointers into the session can be accessed after a timeout.
        OSStatus status = VTCompressionSessionEncodeFrameWithOutputHandler(
            e->session, frame, CMTimeMake(e->index++, e->fps), CMTimeMake(1, e->fps),
            (__bridge CFDictionaryRef)options, NULL,
            ^(OSStatus code, VTEncodeInfoFlags flags, CMSampleBufferRef sample) {
                if (!code && !(flags & kVTEncodeInfo_FrameDropped)) result = (__bridge id)sample;
                dispatch_semaphore_signal(ready);
            });
        CVPixelBufferRelease(frame);
        if (status || dispatch_semaphore_wait(ready,
                dispatch_time(DISPATCH_TIME_NOW, (first ? 750 : 200) * NSEC_PER_MSEC))) return 0;
        return annex_b((__bridge CMSampleBufferRef)result, need_idr, out, MIN(cap, LP_MAX_PACKET));
    }
}

typedef struct {
    VTDecompressionSessionRef session;
    CMVideoFormatDescriptionRef format;
    uint32_t w, h;
} Decoder;

void lp_dec_free(void *ctx) {
    Decoder *d = ctx;
    if (d && d->session) {
        VTDecompressionSessionInvalidate(d->session);
        CFRelease(d->session);
    }
    if (d && d->format) CFRelease(d->format);
    free(d);
}

void *lp_dec_new(uint32_t w, uint32_t h) {
    if (!valid_size(w, h)) return NULL;
    Decoder *d = calloc(1, sizeof(*d));
    if (!d) return NULL;
    d->w = w;
    d->h = h;
    return d;
}

// Extract parameter sets separately. Never forward an in-band resolution
// change directly to the decoder without validating its format first.
typedef struct {
    const uint8_t *sets[2];
    size_t sizes[2];
    bool idr;
} Headers;

static size_t start_code(const uint8_t *p, size_t n) {
    if (n < 3 || p[0] || p[1]) return 0;
    if (p[2] == 1) return 3;
    return n >= 4 && !p[2] && p[3] == 1 ? 4 : 0;
}

static size_t avcc(const uint8_t *data, size_t size, uint8_t *out, size_t cap, Headers *h) {
    size_t pos = 0, written = 0;
    bool picture = false;
    for (unsigned count = 0; pos < size; ++count) {
        size_t prefix = start_code(data + pos, size - pos);
        if (!prefix || count >= 256) return 0;
        pos += prefix;
        size_t begin = pos;
        while (pos < size && !start_code(data + pos, size - pos)) ++pos;
        size_t n = pos - begin;
        const uint8_t *nal = data + begin;
        while (n && !nal[n - 1]) --n;
        if (!n || (nal[0] & 128)) return 0;
        unsigned type = nal[0] & 31;
        if (type == 7 || type == 8) {
            unsigned index = type - 7;
            if (h->sets[index] || n > 65535 || picture) return 0;
            h->sets[index] = nal;
            h->sizes[index] = n;
            continue;
        }
        // Only VCL data is necessary here. Skip AUD, SEI and padding.
        if (type != 1 && type != 5) continue;
        if (picture && h->idr != (type == 5)) return 0;
        picture = true;
        h->idr = type == 5;
        if (cap - written < 4 || n > cap - written - 4) return 0;
        uint32_t be = CFSwapInt32HostToBig((uint32_t)n);
        memcpy(out + written, &be, 4);
        memcpy(out + written + 4, nal, n);
        written += n + 4;
    }
    if (h->idr != (h->sets[0] != NULL) || h->idr != (h->sets[1] != NULL)) return 0;
    return written;
}

static bool configure(Decoder *d, Headers *headers) {
    CMVideoFormatDescriptionRef format = NULL;
    if (CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, 2, headers->sets,
            headers->sizes, 4, &format)) return false;
    CMVideoDimensions dimensions = CMVideoFormatDescriptionGetDimensions(format);
    CGRect crop = CMVideoFormatDescriptionGetCleanAperture(format, true);
    if (!aligned_size(dimensions.width, d->w) || !aligned_size(dimensions.height, d->h) ||
        crop.origin.x != 0 || crop.origin.y != 0 ||
        crop.size.width != d->w || crop.size.height != d->h) {
        CFRelease(format);
        return false;
    }
    if (d->format && CMFormatDescriptionEqual(d->format, format)) {
        CFRelease(format);
        return true;
    }
    VTDecompressionSessionRef session = NULL;
    if (VTDecompressionSessionCreate(NULL, format, NULL,
            (__bridge CFDictionaryRef)attributes(), NULL, &session)) {
        CFRelease(format);
        return false;
    }
    VTSessionSetProperty(session, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    if (d->session) {
        VTDecompressionSessionInvalidate(d->session);
        CFRelease(d->session);
        CFRelease(d->format);
    }
    d->session = session;
    d->format = format;
    return true;
}

int32_t lp_dec_frame(void *ctx, const uint8_t *data, uint32_t size,
                     uint8_t *out, uint32_t cap) {
    @autoreleasepool {
        Decoder *d = ctx;
        if (!d || !data || !size || size > LP_MAX_PACKET || !out) return 0;
        uint32_t expected = d->w * d->h * 3 / 2;
        if (cap < expected) return 0;
        // A three-byte start code expands by one byte per NAL.
        size_t capacity = size + 256;
        CMBlockBufferRef block = NULL;
        if (CMBlockBufferCreateWithMemoryBlock(NULL, NULL, capacity, NULL, NULL,
                0, capacity, kCMBlockBufferAssureMemoryNowFlag, &block)) return 0;
        Headers headers = {0};
        char *bytes = NULL;
        size_t contiguous = 0, length = 0;
        if (!CMBlockBufferGetDataPointer(block, 0, &contiguous, NULL, &bytes) &&
            bytes && contiguous == capacity) {
            length = avcc(data, size, (uint8_t *)bytes, capacity, &headers);
        }
        CMSampleBufferRef sample = NULL;
        CMBlockBufferRef payload = NULL;
        if (length && (!headers.idr || configure(d, &headers)) && d->session &&
            !CMBlockBufferCreateWithBufferReference(NULL, block, 0, length, 0, &payload)) {
            OSStatus status = CMSampleBufferCreateReady(NULL, payload, d->format,
                1, 0, NULL, 1, &length, &sample);
            CFRelease(payload);
            if (status) sample = NULL;
        }
        CFRelease(block);
        if (!sample) return 0;
        // Both asynchronous and temporal processing flags stay clear.
        // VideoToolbox calls the output handler before DecodeFrame returns.
        __block bool copied = false;
        OSStatus status = VTDecompressionSessionDecodeFrameWithOutputHandler(
            d->session, sample, 0, NULL,
            ^(OSStatus code, VTDecodeInfoFlags flags, CVImageBufferRef image,
              CMTime pts, CMTime duration) {
                (void)pts;
                (void)duration;
                if (!code && !(flags & kVTDecodeInfo_FrameDropped))
                    copied = pixels(image, d->w, d->h, NULL, out);
            });
        CFRelease(sample);
        return !status && copied ? (int32_t)expected : 0;
    }
}
