// The Mac's windows, their pictures, H.264, and its mouse and keyboard. `mac.rs`
// is the only caller; what each function promises is said there.
#import <AppKit/AppKit.h>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <VideoToolbox/VideoToolbox.h>
#include <dlfcn.h>
#include <pthread.h>

// Marks what comes from here, so that it is not taken for the person's own hand.
static const int64_t OURS = 0x626c6f6f70;

int32_t bloop_screen_allowed(int32_t ask) {
    if (CGPreflightScreenCaptureAccess()) return 1;
    // The system asks once. After that only its settings help.
    return ask ? CGRequestScreenCaptureAccess() : 0;
}

static NSDictionary *described(NSDictionary *w) {
    CGRect at = CGRectZero;
    NSDictionary *bounds = w[(id)kCGWindowBounds];
    if (bounds) CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, &at);
    pid_t pid = [w[(id)kCGWindowOwnerPID] intValue];
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    return @{
        @"id" : w[(id)kCGWindowNumber] ?: @0,
        @"app" : app.localizedName ?: w[(id)kCGWindowOwnerName] ?: @"",
        @"program" : app.bundleIdentifier ?: @"",
        @"title" : w[(id)kCGWindowName] ?: @"",
        @"place" : @[
            @((int)at.origin.x), @((int)at.origin.y), @((int)at.size.width), @((int)at.size.height)
        ],
        @"pid" : @(pid),
    };
}
// `one` is 0 for all of them. The text is freed with `free`.
char *bloop_windows(uint32_t one) {
    @autoreleasepool {
        CGWindowListOption which =
            one ? kCGWindowListOptionIncludingWindow
                : kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements;
        NSArray *all = CFBridgingRelease(CGWindowListCopyWindowInfo(which, one));
        NSMutableArray *out = [NSMutableArray new];
        for (NSDictionary *w in all) {
            if ([w[(id)kCGWindowLayer] intValue] != 0) continue;
            NSDictionary *d = described(w);
            if ([d[@"place"][2] intValue] < 60 || [d[@"place"][3] intValue] < 40) continue;
            [out addObject:d];
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:out options:0 error:nil];
        if (!json) return NULL;
        char *text = calloc(json.length + 1, 1);
        if (text) memcpy(text, json.bytes, json.length);
        return text;
    }
}

typedef void (*FrameTo)(void *to, const uint8_t *bytes, size_t stride, size_t w, size_t h);
typedef void (*GoneTo)(void *to);

@interface BloopCapture : NSObject <SCStreamOutput, SCStreamDelegate>
@property(strong) SCStream *stream;
@property(strong) dispatch_queue_t queue;
@property FrameTo frame;
@property GoneTo gone;
@property void *to;
@property(strong) NSString *status;
@end
@implementation BloopCapture
- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !self.to || !CMSampleBufferIsValid(sample)) return;
    NSArray *about = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
    NSNumber *status = [about.firstObject objectForKey:self.status];
    if (status && status.integerValue != SCFrameStatusComplete &&
        status.integerValue != SCFrameStatusStarted)
        return;
    CVPixelBufferRef px = CMSampleBufferGetImageBuffer(sample);
    if (!px || CVPixelBufferLockBaseAddress(px, kCVPixelBufferLock_ReadOnly)) return;
    const uint8_t *bytes = CVPixelBufferGetBaseAddress(px);
    if (bytes)
        self.frame(self.to, bytes, CVPixelBufferGetBytesPerRow(px), CVPixelBufferGetWidth(px),
                   CVPixelBufferGetHeight(px));
    CVPixelBufferUnlockBaseAddress(px, kCVPixelBufferLock_ReadOnly);
}
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    // On the same queue as the pictures, so that nothing comes after the end.
    dispatch_async(self.queue, ^{
      if (self.to) self.gone(self.to);
    });
}
@end

static void *kit(void) {
    static void *lib;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      lib = dlopen("/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit",
                   RTLD_LAZY);
    });
    return lib;
}
// `why`: 1 not allowed, 2 gone, 3 failed.
void *bloop_capture_open(uint32_t id_, size_t most_w, size_t most_h, FrameTo frame, GoneTo gone,
                         void *to, int32_t *why) {
    @autoreleasepool {
        *why = 3;
        void *lib = kit();
        if (!lib) return NULL;
        if (!bloop_screen_allowed(1)) {
            *why = 1;
            return NULL;
        }
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        dispatch_time_t (^soon)(void) = ^{
          return dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC);
        };
        __block SCWindow *window;
        [NSClassFromString(@"SCShareableContent")
            getShareableContentExcludingDesktopWindows:YES
                                   onScreenWindowsOnly:NO
                                     completionHandler:^(SCShareableContent *all, NSError *e) {
                                       for (SCWindow *w in all.windows)
                                           if (w.windowID == id_) window = w;
                                       dispatch_semaphore_signal(done);
                                     }];
        if (dispatch_semaphore_wait(done, soon())) return NULL;
        if (!window) {
            *why = 2;
            return NULL;
        }
        // Only this window, wherever it is and whatever lies over it.
        SCContentFilter *only = [[NSClassFromString(@"SCContentFilter") alloc]
            initWithDesktopIndependentWindow:window];
        SCStreamConfiguration *how = [NSClassFromString(@"SCStreamConfiguration") new];
        double scale = 2;
        if (@available(macOS 14.0, *)) {
            scale = only.pointPixelScale;
            how.ignoreShadowsSingleWindow = YES;
            how.captureResolution = SCCaptureResolutionBest;
        }
        double w = window.frame.size.width * scale, h = window.frame.size.height * scale;
        double less = MIN(1.0, MIN(most_w / MAX(w, 1), most_h / MAX(h, 1)));
        how.width = MAX(2, (size_t)(w * less) & ~(size_t)1);
        how.height = MAX(2, (size_t)(h * less) & ~(size_t)1);
        how.scalesToFit = YES;
        how.pixelFormat = kCVPixelFormatType_32BGRA;
        how.colorSpaceName = kCGColorSpaceSRGB;
        how.minimumFrameInterval = CMTimeMake(1, 30);
        how.showsCursor = YES;
        how.queueDepth = 4;
        BloopCapture *c = [BloopCapture new];
        CFStringRef *status = dlsym(lib, "SCStreamFrameInfoStatus");
        c.status = status ? (__bridge NSString *)*status : @"";
        c.queue = dispatch_queue_create("bloop.screen", DISPATCH_QUEUE_SERIAL);
        c.frame = frame;
        c.gone = gone;
        c.to = to;
        c.stream = [[NSClassFromString(@"SCStream") alloc] initWithFilter:only
                                                            configuration:how
                                                                 delegate:c];
        NSError *e;
        if (!c.stream || ![c.stream addStreamOutput:c
                                               type:SCStreamOutputTypeScreen
                                 sampleHandlerQueue:c.queue
                                              error:&e])
            return NULL;
        __block BOOL ok = NO;
        [c.stream startCaptureWithCompletionHandler:^(NSError *e) {
          ok = e == nil;
          dispatch_semaphore_signal(done);
        }];
        if (dispatch_semaphore_wait(done, soon()) || !ok) {
            dispatch_sync(c.queue, ^{
              c.to = NULL;
            });
            [c.stream stopCaptureWithCompletionHandler:nil];
            return NULL;
        }
        *why = 0;
        return (void *)CFBridgingRetain(c);
    }
}
// Once this is back, nothing is called any more.
void bloop_capture_close(void *capture) {
    @autoreleasepool {
        BloopCapture *c = CFBridgingRelease(capture);
        dispatch_sync(c.queue, ^{
          c.to = NULL;
        });
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [c.stream stopCaptureWithCompletionHandler:^(NSError *e) {
          dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC));
    }
}

typedef void (*UnitTo)(void *to, const uint8_t *bytes, size_t len, int32_t anew);
typedef struct {
    VTCompressionSessionRef session;
    CVPixelBufferRef px;
    int64_t n;
    int32_t kbps;
    UnitTo unit;
    void *to;
} Encoder;

static void encoded(void *encoder, void *unused, OSStatus failed, VTEncodeInfoFlags flags,
                    CMSampleBufferRef s) {
    Encoder *e = encoder;
    if (failed || !s || !e->to || !CMSampleBufferDataIsReady(s)) return;
    @autoreleasepool {
        NSArray *about = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(s, false);
        BOOL anew = ![[about.firstObject objectForKey:(id)kCMSampleAttachmentKey_NotSync] boolValue];
        NSMutableData *out = [NSMutableData new];
        static const uint8_t start[4] = {0, 0, 0, 1};
        if (anew) {
            CMFormatDescriptionRef f = CMSampleBufferGetFormatDescription(s);
            size_t count = 0;
            CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, 0, NULL, NULL, &count, NULL);
            for (size_t i = 0; i < count; i++) {
                const uint8_t *set;
                size_t len;
                if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, i, &set, &len, NULL, NULL))
                    return;
                [out appendBytes:start length:4];
                [out appendBytes:set length:len];
            }
        }
        CMBlockBufferRef block = CMSampleBufferGetDataBuffer(s);
        size_t len = CMBlockBufferGetDataLength(block);
        NSMutableData *raw = [NSMutableData dataWithLength:len];
        if (CMBlockBufferCopyDataBytes(block, 0, len, raw.mutableBytes)) return;
        // Lengths become start codes.
        const uint8_t *p = raw.bytes;
        for (size_t at = 0; at + 4 <= len;) {
            size_t n = (size_t)p[at] << 24 | p[at + 1] << 16 | p[at + 2] << 8 | p[at + 3];
            at += 4;
            if (n > len - at) return;
            [out appendBytes:start length:4];
            [out appendBytes:p + at length:n];
            at += n;
        }
        e->unit(e->to, out.bytes, out.length, anew);
    }
}
static void set(Encoder *e, CFStringRef key, id value) {
    VTSessionSetProperty(e->session, key, (__bridge CFTypeRef)value);
}
void bloop_encoder_close(Encoder *e) {
    if (e->session) {
        VTCompressionSessionInvalidate(e->session);
        CFRelease(e->session);
    }
    CVPixelBufferRelease(e->px);
    free(e);
}
Encoder *bloop_encoder_open(int32_t w, int32_t h) {
    @autoreleasepool {
        Encoder *e = calloc(1, sizeof(Encoder));
        if (!e) return NULL;
        NSDictionary *px = @{(id)kCVPixelBufferIOSurfacePropertiesKey : @{}};
        NSDictionary *quick =
            @{(id)kVTVideoEncoderSpecification_EnableLowLatencyRateControl : @YES};
        CVPixelBufferCreate(NULL, w, h, kCVPixelFormatType_32BGRA, (__bridge CFDictionaryRef)px,
                            &e->px);
        // Not every encoder can do low latency at every size.
        for (int i = 0; i < 2 && !e->session; i++)
            VTCompressionSessionCreate(NULL, w, h, kCMVideoCodecType_H264,
                                       i ? NULL : (__bridge CFDictionaryRef)quick, NULL, NULL,
                                       encoded, e, &e->session);
        if (!e->px || !e->session) {
            bloop_encoder_close(e);
            return NULL;
        }
        set(e, kVTCompressionPropertyKey_RealTime, @YES);
        set(e, kVTCompressionPropertyKey_AllowFrameReordering, @NO);
        set(e, kVTCompressionPropertyKey_ProfileLevel, (id)kVTProfileLevel_H264_High_AutoLevel);
        // Only when asked for: a fresh one costs the most.
        set(e, kVTCompressionPropertyKey_MaxKeyFrameInterval, @(1 << 30));
        set(e, kVTCompressionPropertyKey_ExpectedFrameRate, @30);
        set(e, kVTCompressionPropertyKey_ColorPrimaries, (id)kCVImageBufferColorPrimaries_ITU_R_709_2);
        set(e, kVTCompressionPropertyKey_TransferFunction,
            (id)kCVImageBufferTransferFunction_ITU_R_709_2);
        set(e, kVTCompressionPropertyKey_YCbCrMatrix, (id)kCVImageBufferYCbCrMatrix_ITU_R_709_2);
        VTCompressionSessionPrepareToEncodeFrames(e->session);
        return e;
    }
}
// Calls `unit` before it is back, at most once. 0 if it went well.
int32_t bloop_encode(Encoder *e, const uint8_t *bgra, int32_t anew, int32_t kbps, UnitTo unit,
                     void *to) {
    @autoreleasepool {
        if (e->kbps != kbps) {
            e->kbps = kbps;
            set(e, kVTCompressionPropertyKey_AverageBitRate, @((int64_t)kbps * 1000));
        }
        if (CVPixelBufferLockBaseAddress(e->px, 0)) return 1;
        uint8_t *there = CVPixelBufferGetBaseAddress(e->px);
        size_t stride = CVPixelBufferGetBytesPerRow(e->px), line = CVPixelBufferGetWidth(e->px) * 4;
        for (size_t y = 0; y < CVPixelBufferGetHeight(e->px); y++)
            memcpy(there + y * stride, bgra + y * line, line);
        CVPixelBufferUnlockBaseAddress(e->px, 0);
        NSDictionary *how = anew ? @{(id)kVTEncodeFrameOptionKey_ForceKeyFrame : @YES} : nil;
        e->unit = unit;
        e->to = to;
        CMTime at = CMTimeMake(e->n++, 30);
        OSStatus bad = VTCompressionSessionEncodeFrame(e->session, e->px, at, kCMTimeInvalid,
                                                       (__bridge CFDictionaryRef)how, NULL, NULL);
        // The buffer is used again, so it must be done with it.
        OSStatus late = VTCompressionSessionCompleteFrames(e->session, kCMTimeInvalid);
        e->to = NULL;
        return bad || late;
    }
}

int32_t bloop_hands_allowed(void) {
    return CGPreflightPostEventAccess() || CGRequestPostEventAccess();
}
typedef void (*NoticeTo)(void *to);
typedef struct {
    NoticeTo notice;
    void *to;
    CFMachPortRef tap;
    CFRunLoopRef loop;
    dispatch_semaphore_t ready, over;
} Person;
static CGEventRef noticed(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *person) {
    Person *p = person;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        // Not knowing counts as the person being there.
        CGEventTapEnable(p->tap, true);
        p->notice(p->to);
    } else if (CGEventGetIntegerValueField(event, kCGEventSourceUserData) != OURS) {
        p->notice(p->to);
    }
    return event;
}
static void *watch(void *person) {
    Person *p = person;
    @autoreleasepool {
        CGEventMask all = 0;
        CGEventType types[] = {kCGEventLeftMouseDown, kCGEventRightMouseDown, kCGEventOtherMouseDown,
                               kCGEventMouseMoved,    kCGEventLeftMouseDragged,
                               kCGEventRightMouseDragged, kCGEventScrollWheel, kCGEventKeyDown,
                               kCGEventFlagsChanged};
        for (size_t i = 0; i < sizeof(types) / sizeof(*types); i++) all |= CGEventMaskBit(types[i]);
        p->tap = CGEventTapCreate(kCGSessionEventTap, kCGTailAppendEventTap,
                                  kCGEventTapOptionListenOnly, all, noticed, p);
        CFRunLoopSourceRef source =
            p->tap ? CFMachPortCreateRunLoopSource(NULL, p->tap, 0) : NULL;
        p->loop = (CFRunLoopRef)CFRetain(CFRunLoopGetCurrent());
        if (source) CFRunLoopAddSource(p->loop, source, kCFRunLoopCommonModes);
        dispatch_semaphore_signal(p->ready);
        if (source) {
            CFRunLoopRun();
            CGEventTapEnable(p->tap, false);
            CFRelease(source);
        }
        if (p->tap) CFRelease(p->tap);
    }
    dispatch_semaphore_signal(p->over);
    return NULL;
}
void bloop_person_leave(Person *p) {
    CFRunLoopPerformBlock(p->loop, kCFRunLoopCommonModes, ^{
      CFRunLoopStop(CFRunLoopGetCurrent());
    });
    CFRunLoopWakeUp(p->loop);
    dispatch_semaphore_wait(p->over, DISPATCH_TIME_FOREVER);
    CFRelease(p->loop);
    p->ready = p->over = nil;
    free(p);
}
Person *bloop_person_watch(NoticeTo notice, void *to) {
    Person *p = calloc(1, sizeof(Person));
    if (!p) return NULL;
    p->notice = notice;
    p->to = to;
    p->ready = dispatch_semaphore_create(0);
    p->over = dispatch_semaphore_create(0);
    pthread_t thread;
    if (pthread_create(&thread, NULL, watch, p)) {
        p->ready = p->over = nil;
        free(p);
        return NULL;
    }
    pthread_detach(thread);
    dispatch_semaphore_wait(p->ready, DISPATCH_TIME_FOREVER);
    if (p->tap) return p;
    dispatch_semaphore_wait(p->over, DISPATCH_TIME_FOREVER);
    CFRelease(p->loop);
    p->ready = p->over = nil;
    free(p);
    return NULL;
}

// Whether what is done now lands in this window. With `keys`, whether it gets
// what is typed; otherwise whether it is what one sees at x, y.
int32_t bloop_in_front(uint32_t window, int32_t pid, int32_t keys, double x, double y) {
    @autoreleasepool {
        if (keys && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid)
            return 0;
        NSArray *all = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, 0));
        for (NSDictionary *w in all) {
            int layer = [w[(id)kCGWindowLayer] intValue];
            BOOL its = [w[(id)kCGWindowOwnerPID] intValue] == pid;
            BOOL it = [w[(id)kCGWindowNumber] unsignedIntValue] == window;
            if ([w[(id)kCGWindowAlpha] doubleValue] == 0) continue;
            if (keys) {
                if (layer != 0) continue;
                return it;
            }
            CGRect at;
            NSDictionary *bounds = w[(id)kCGWindowBounds];
            if (!bounds || !CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)bounds, &at))
                continue;
            if (!CGRectContainsPoint(at, CGPointMake(x, y))) continue;
            // Its own menus lie over it.
            return it || (its && layer > 0);
        }
        return 0;
    }
}
void bloop_to_front(int32_t pid) {
    @autoreleasepool {
        [[NSRunningApplication runningApplicationWithProcessIdentifier:pid]
            activateWithOptions:NSApplicationActivateAllWindows];
    }
}
static int32_t post(CGEventRef e) {
    if (!e) return 0;
    CGEventSetIntegerValueField(e, kCGEventSourceUserData, OURS);
    CGEventPost(kCGHIDEventTap, e);
    CFRelease(e);
    return 1;
}
// `what`: 0 move, 1 press, 2 let go. `button`: 0 left, 1 right, -1 none held.
int32_t bloop_mouse(int32_t what, int32_t button, double x, double y, int32_t clicks) {
    CGMouseButton b = button == 1 ? kCGMouseButtonRight : kCGMouseButtonLeft;
    CGEventType t = what == 1   ? (button == 1 ? kCGEventRightMouseDown : kCGEventLeftMouseDown)
                    : what == 2 ? (button == 1 ? kCGEventRightMouseUp : kCGEventLeftMouseUp)
                    : button == 1 ? kCGEventRightMouseDragged
                    : button == 0 ? kCGEventLeftMouseDragged
                                  : kCGEventMouseMoved;
    CGEventRef e = CGEventCreateMouseEvent(NULL, t, CGPointMake(x, y), b);
    if (e && what) CGEventSetIntegerValueField(e, kCGMouseEventClickState, clicks);
    return post(e);
}
int32_t bloop_scroll(double x, double y, int32_t dx, int32_t dy) {
    bloop_mouse(0, -1, x, y, 0);
    return post(CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, dy, dx));
}
int32_t bloop_key(uint16_t code, int32_t down, uint64_t flags) {
    CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down != 0);
    if (e) CGEventSetFlags(e, flags);
    return post(e);
}
int32_t bloop_text(const uint16_t *units, size_t len) {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, 0, down);
        if (e) {
            CGEventSetFlags(e, 0);
            CGEventKeyboardSetUnicodeString(e, len, units);
        }
        if (!post(e)) return 0;
    }
    return 1;
}
