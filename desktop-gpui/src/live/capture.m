// Own one complete ScreenCaptureKit buffer between reads. The consumer
// requests only the latest frame, never a backlog of RGB conversions.
#import <Accelerate/Accelerate.h>
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreServices/CoreServices.h>
#import <Foundation/Foundation.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <Security/Security.h>

API_AVAILABLE(macos(12.3))
@interface LPDesktopFrames : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) dispatch_semaphore_t first;
@property(nonatomic, assign) CVPixelBufferRef latest;
@property(nonatomic) size_t width, height;
@property(nonatomic) CGDirectDisplayID display;
@property(nonatomic) CGRect bounds;
@property(nonatomic) BOOL ended, dirty;
- (void)replaceBuffer:(CVPixelBufferRef)buffer;
@end

@implementation LPDesktopFrames
// Called while holding the output lock. Retain first, even if a surface
// is reused. A snapshot held by the consumer remains valid independently.
- (void)replaceBuffer:(CVPixelBufferRef)buffer {
    CVPixelBufferRef old = _latest;
    _latest = buffer ? CVPixelBufferRetain(buffer) : NULL;
    self.dirty = buffer != NULL;
    if (old) CVPixelBufferRelease(old);
}

- (void)dealloc {
    if (_latest) CVPixelBufferRelease(_latest);
}

- (void)finish {
    @synchronized (self) {
        self.ended = YES;
        [self replaceBuffer:NULL];
        dispatch_semaphore_signal(self.first);
    }
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    [self finish];
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample)) return;
    NSArray *all = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
    NSDictionary *info = all.firstObject;
    NSNumber *status = info[SCStreamFrameInfoStatus];
    if (!status) return;
    switch (status.integerValue) {
        case SCFrameStatusComplete: break;
        case SCFrameStatusIdle:
        case SCFrameStatusStarted: return;
        default: [self finish]; return;
    }
    CVPixelBufferRef pixels = CMSampleBufferGetImageBuffer(sample);
    if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA) {
        [self finish];
        return;
    }
    @synchronized (self) {
        // Configuration changes can leave samples with old dimensions in flight.
        if (!self.ended && CVPixelBufferGetWidth(pixels) == self.width &&
            CVPixelBufferGetHeight(pixels) == self.height) {
            BOOL first = !self.latest;
            [self replaceBuffer:pixels];
            if (first) dispatch_semaphore_signal(self.first);
        }
    }
}

- (void)close {
    [self finish];
    [self.stream stopCaptureWithCompletionHandler:nil];
    self.stream = nil;
}
@end

// Matches Status in permissions.rs. No Objective-C objects cross the FFI.
typedef struct {
    uint32_t major;
    bool supported, screen, control, installed;
} LPMacPermissions;

LPMacPermissions lp_mac_access_status(void) {
    @autoreleasepool {
        LPMacPermissions status = {0};
        status.major = (uint32_t)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion;
        NSString *path = NSBundle.mainBundle.bundlePath;
        NSString *userApps = [NSHomeDirectory() stringByAppendingString:@"/Applications/"];
        status.installed = [path.pathExtension.lowercaseString isEqualToString:@"app"] &&
            ([path hasPrefix:@"/Applications/"] || [path hasPrefix:userApps]);
        if (@available(macOS 12.3, *)) {
            status.supported = true;
            status.screen = CGPreflightScreenCaptureAccess();
            status.control = CGPreflightPostEventAccess();
        }
        return status;
    }
}

// Both actions are local UI choices. Repeated requests may no longer trigger
// an OS prompt, so also offer the corresponding System Settings panel.
bool lp_mac_request_access(bool screen) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return false;
        if (@available(macOS 12.3, *)) {
            if (screen) {
                if (!CGPreflightScreenCaptureAccess()) CGRequestScreenCaptureAccess();
            } else if (!CGPreflightPostEventAccess()) {
                CGRequestPostEventAccess();
            }
            NSString *pane = screen ?
                @"x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture" :
                @"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
            return [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:pane]];
        }
        return false;
    }
}

bool lp_mac_reveal_app(void) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return false;
        NSURL *bundle = NSBundle.mainBundle.bundleURL;
        if (!bundle.isFileURL || ![bundle.pathExtension.lowercaseString isEqualToString:@"app"] ||
            ![NSFileManager.defaultManager fileExistsAtPath:bundle.path]) return false;
        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[bundle]];
        return true;
    }
}

// Called on the host worker after consent. Even a same-account connection
// cannot request OS permissions. The user can retry after granting locally.
int lp_mac_permissions(bool watch) {
    if (@available(macOS 12.3, *)) {
        if (!CGPreflightScreenCaptureAccess()) return 1;
        if (!watch && !CGPreflightPostEventAccess()) return 2;
        return 0;
    }
    return 3;
}

static bool waitFor(dispatch_semaphore_t semaphore) {
    return dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0;
}

void lp_mac_pixels(uint32_t displayID, uint32_t *width, uint32_t *height) {
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(displayID);
    if (!mode) return;
    *width = (uint32_t)CGDisplayModeGetPixelWidth(mode);
    *height = (uint32_t)CGDisplayModeGetPixelHeight(mode);
    CGDisplayModeRelease(mode);
}

static SCStreamConfiguration *configuration(uint32_t width, uint32_t height, uint8_t fps)
    API_AVAILABLE(macos(12.3)) {
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    config.width = width;
    config.height = height;
    config.pixelFormat = kCVPixelFormatType_32BGRA;
    config.minimumFrameInterval = CMTimeMake(1, fps);
    config.queueDepth = 3;
    config.showsCursor = YES;
    return config;
}

bool lp_mac_configure(void *handle, uint32_t width, uint32_t height, uint8_t fps) {
    @autoreleasepool {
        if (@available(macOS 12.3, *)) {
            LPDesktopFrames *output = (__bridge LPDesktopFrames *)handle;
            @synchronized (output) {
                if (output.ended) return false;
                if (output.width != width || output.height != height) {
                    output.width = width;
                    output.height = height;
                    [output replaceBuffer:NULL];
                }
            }
            [output.stream updateConfiguration:configuration(width, height, fps)
                completionHandler:^(NSError *error) {
                    if (error) [output finish];
                }];
            return true;
        }
    }
    return false;
}

void *lp_mac_open(uint32_t displayID, uint32_t width, uint32_t height, uint8_t fps) {
    @autoreleasepool {
        if (@available(macOS 12.3, *)) {
            // A late callback after a timeout can only return the display.
            // It cannot start a stream after the caller has left.
            dispatch_semaphore_t found = dispatch_semaphore_create(0);
            __block SCDisplay *display = nil;
            [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                onScreenWindowsOnly:YES completionHandler:^(SCShareableContent *content, NSError *error) {
                for (SCDisplay *candidate in content.displays) {
                    if (candidate.displayID == displayID) {
                        display = candidate;
                        break;
                    }
                }
                dispatch_semaphore_signal(found);
            }];
            if (!waitFor(found) || !display || displayID != CGMainDisplayID()) return NULL;
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
            SCStreamConfiguration *config = configuration(width, height, fps);

            LPDesktopFrames *output = [LPDesktopFrames new];
            output.first = dispatch_semaphore_create(0);
            output.width = width;
            output.height = height;
            output.display = displayID;
            output.bounds = CGDisplayBounds(displayID);
            output.stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:output];
            dispatch_queue_t queue = dispatch_queue_create("cn.xjfyt.lumapier.frames", DISPATCH_QUEUE_SERIAL);
            if (![output.stream addStreamOutput:output type:SCStreamOutputTypeScreen
                             sampleHandlerQueue:queue error:NULL]) {
                output.stream = nil;
                return NULL;
            }
            [output.stream startCaptureWithCompletionHandler:^(NSError *error) {
                if (error) [output finish];
            }];
            if (!waitFor(output.first)) {
                [output close];
                return NULL;
            }
            @synchronized (output) {
                if (!output.ended && output.latest) return (__bridge_retained void *)output;
            }
            [output close];
        }
    }
    return NULL;
}

void lp_mac_close(void *handle) {
    @autoreleasepool {
        if (@available(macOS 12.3, *)) {
            LPDesktopFrames *output = (__bridge_transfer LPDesktopFrames *)handle;
            [output close];
        }
    }
}

typedef uint8_t *(*LPGetOutput)(void *context, size_t length);

int lp_mac_read(void *handle, void *context, LPGetOutput acquire, bool force) {
    @autoreleasepool {
        if (@available(macOS 12.3, *)) {
            LPDesktopFrames *output = (__bridge LPDesktopFrames *)handle;
            if (output.display != CGMainDisplayID() ||
                !CGRectEqualToRect(output.bounds, CGDisplayBounds(output.display)) ||
                !CGPreflightScreenCaptureAccess()) return -1;
            CVPixelBufferRef pixels;
            @synchronized (output) {
                if (output.ended) return -1;
                if (!output.latest) return 0;
                if (!output.dirty && !force) return 2;
                pixels = CVPixelBufferRetain(output.latest);
                output.dirty = NO;
            }
            // The caller exposes the buffer only on success. Write every byte
            // of the packed RGB rows, without an intermediate cleared image.
            int result = -1;
            if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) == kCVReturnSuccess) {
                size_t width = CVPixelBufferGetWidth(pixels);
                size_t height = CVPixelBufferGetHeight(pixels);
                vImage_Buffer src = { CVPixelBufferGetBaseAddress(pixels), height, width,
                                      CVPixelBufferGetBytesPerRow(pixels) };
                if (context && acquire && src.data && src.rowBytes >= width * 4) {
                    uint8_t *bytes = acquire(context, width * height * 3);
                    vImage_Buffer dst = { bytes, height, width, width * 3 };
                    if (bytes && vImageConvert_BGRA8888toRGB888(&src, &dst,
                            kvImageNoFlags) == kvImageNoError) {
                        result = 1;
                    }
                }
                if (CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) !=
                    kCVReturnSuccess) result = -1;
            }
            CVPixelBufferRelease(pixels);
            @synchronized (output) {
                return output.ended ? -1 : result;
            }
        }
    }
    return -1;
}

bool lp_mac_can_control(void *handle) {
    if (@available(macOS 12.3, *)) {
        LPDesktopFrames *output = (__bridge LPDesktopFrames *)handle;
        if (output.display != CGMainDisplayID() ||
            !CGRectEqualToRect(output.bounds, CGDisplayBounds(output.display)) ||
            !CGPreflightScreenCaptureAccess() || !CGPreflightPostEventAccess()) return false;
        @synchronized (output) {
            return !output.ended;
        }
    }
    return false;
}

static bool postEvent(CGEventRef event, uint64_t flags) {
    if (!event) return false;
    CGEventSetFlags(event, flags);
    CGEventPost(kCGHIDEventTap, event);
    CFRelease(event);
    return true;
}

bool lp_mac_key(uint16_t key, bool down, uint64_t flags) {
    return postEvent(CGEventCreateKeyboardEvent(NULL, key, down), flags);
}

bool lp_mac_pointer(double x, double y, uint8_t button, uint8_t action,
                    int32_t delta, int32_t clicks, uint64_t flags) {
    CGPoint point = CGPointMake(x, y);
    CGEventRef event;
    if (delta) {
        event = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitLine, 1, delta);
        if (event) CGEventSetLocation(event, point);
    } else {
        static const CGEventType types[3][3] = {
            { kCGEventLeftMouseUp, kCGEventLeftMouseDown, kCGEventLeftMouseDragged },
            { kCGEventRightMouseUp, kCGEventRightMouseDown, kCGEventRightMouseDragged },
            { kCGEventOtherMouseUp, kCGEventOtherMouseDown, kCGEventOtherMouseDragged }
        };
        if (button > 2 || action > 3) return false;
        CGEventType type = action == 3 ? kCGEventMouseMoved : types[button][action];
        event = CGEventCreateMouseEvent(NULL, type, point, button);
        if (event && action < 2) CGEventSetIntegerValueField(event, kCGMouseEventClickState, clicks);
    }
    return postEvent(event, flags);
}

// Local UI approval precedes this request. Only show the system dialog.
bool lp_mac_power_dialog(bool restart) {
    @autoreleasepool {
        if (![NSThread isMainThread] || !NSApp.isActive) return false;
        NSAppleEventDescriptor *target = [NSAppleEventDescriptor descriptorWithBundleIdentifier:@"com.apple.loginwindow"];
        if (!target) return false;
        NSAppleEventDescriptor *event = [NSAppleEventDescriptor appleEventWithEventClass:kCoreEventClass
            eventID:(restart ? kAEShowRestartDialog : kAEShowShutdownDialog) targetDescriptor:target
            returnID:kAutoGenerateReturnID transactionID:kAnyTransactionID];
        NSError *error = nil;
        [event sendEventWithOptions:NSAppleEventSendNoReply | NSAppleEventSendCanInteract
                            timeout:5.0 error:&error];
        return event != nil && error == nil;
    }
}

// Inspect only a local application package. Reading its Info dictionary does
// not load code from the bundle. Reject helpers, background agents and apps
// whose signing identity does not chain to an Apple-trusted certificate.
bool lp_mac_app_identity(const char *path, char *output, size_t size) {
    @autoreleasepool {
        NSString *file = [NSString stringWithUTF8String:path];
        if (!file || ![file.stringByResolvingSymlinksInPath isEqual:file]) return false;
        NSURL *url = [NSURL fileURLWithPath:file isDirectory:YES];
        NSNumber *local = nil;
        if (![url getResourceValue:&local forKey:NSURLVolumeIsLocalKey error:nil] || !local.boolValue) return false;
        NSBundle *app = [NSBundle bundleWithURL:url];
        NSDictionary *info = app.infoDictionary;
        NSString *identifier = app.bundleIdentifier;
        NSString *program = app.executablePath;
        if (!identifier.length || ![info[@"CFBundlePackageType"] isEqual:@"APPL"] ||
            [info[@"LSUIElement"] boolValue] || [info[@"LSBackgroundOnly"] boolValue] ||
            ![program hasPrefix:[file stringByAppendingString:@"/Contents/MacOS/"]] ||
            ![program.stringByResolvingSymlinksInPath isEqual:program]) return false;
        return [identifier getCString:output maxLength:size encoding:NSUTF8StringEncoding];
    }
}

bool lp_mac_app_trusted(const char *path, bool launching) {
    @autoreleasepool {
        NSString *file = [NSString stringWithUTF8String:path];
        if (!file) return false;
        NSURL *url = [NSURL fileURLWithPath:file isDirectory:YES];
        SecStaticCodeRef code = NULL;
        SecRequirementRef requirement = NULL;
        if (SecStaticCodeCreateWithPath((__bridge CFURLRef)url, kSecCSDefaultFlags, &code) != errSecSuccess) return false;
        SecCSFlags flags = launching ? kSecCSDefaultFlags : kSecCSDoNotValidateResources;
        bool trusted = SecRequirementCreateWithString(CFSTR("anchor apple generic"), kSecCSDefaultFlags, &requirement) == errSecSuccess &&
            SecStaticCodeCheckValidity(code, flags, requirement) == errSecSuccess;
        if (requirement) CFRelease(requirement);
        CFRelease(code);
        return trusted;
    }
}

bool lp_mac_app_icon(const char *path, uint8_t *rgba) {
    @autoreleasepool {
        NSString *file = [NSString stringWithUTF8String:path];
        if (!file) return false;
        NSImage *icon = [NSWorkspace.sharedWorkspace iconForFile:file];
        NSRect rect = NSMakeRect(0, 0, 32, 32);
        CGImageRef image = [icon CGImageForProposedRect:&rect context:nil hints:nil];
        if (!image) return false;
        CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
        if (!space) return false;
        CGContextRef ctx = CGBitmapContextCreate(rgba, 32, 32, 8, 128, space,
            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(space);
        if (!ctx) return false;
        CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
        CGContextDrawImage(ctx, CGRectMake(0, 0, 32, 32), image);
        CGContextRelease(ctx);
        return true;
    }
}
