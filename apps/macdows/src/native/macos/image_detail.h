// Only a geometry change needs a fast, unfiltered preview. Once the panel
// has settled, a caret blink must not switch the entire layer back to linear
// interpolation. All slot state belongs to the main queue.
#import <CoreImage/CoreImage.h>

static void cancelDetail(MDSurface *slot) {
    ++slot->pictureRevision;
    slot->detailReady = NO;
}

static void showPicture(MDSurface *slot, id image) {
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    slot->textView.imageLayer.contents = image;
    [CATransaction commit];
}

static void clearPicture(MDSurface *slot) {
    cancelDetail(slot);
    slot->sourcePicture = nil;
    showPicture(slot, nil);
}

static BOOL detailVisible(MDSurface *slot) {
    return slot->view.phase == MD_WINDOW && slot->view.visible && !slot->view.miniaturized;
}

static CGSize backingPixels(MDSurface *slot) {
    CGFloat density = MAX(slot->view.backingScaleFactor, 1.);
    return CGSizeMake(round(NSWidth(slot->textView.bounds) * density),
                      round(NSHeight(slot->textView.bounds) * density));
}

static dispatch_queue_t detailQueue(void) {
    static dispatch_queue_t rendering;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        rendering = dispatch_queue_create("dev.macdows.retina", DISPATCH_QUEUE_SERIAL);
    });
    return rendering;
}

// Called on the render queue. Always sample the original, even on resize.
static id scaledPicture(CGImageRef image, CGSize size, double sx, double sy) {
    static CIContext *ci;
    if (!ci)
        ci = [CIContext contextWithOptions:@{kCIContextCacheIntermediates : @NO}];
    CIImage *input = [[CIImage imageWithCGImage:image] imageByClampingToExtent];
    CIImage *fine = [input imageByApplyingFilter:@"CILanczosScaleTransform"
                             withInputParameters:@{
                                 kCIInputScaleKey : @(sy),
                                 kCIInputAspectRatioKey : @(sx / sy)
                             }];
    if (sx > 1.12 && sy > 1.12)
        fine = [fine imageByApplyingFilter:@"CISharpenLuminance"
                       withInputParameters:@{
                           kCIInputSharpnessKey : @.19
                       }];
    if (!fine)
        return nil;
    return CFBridgingRelease([ci createCGImage:fine fromRect:(CGRect){CGPointZero, size}]);
}

static void renderLatest(MDSurface *slot) {
    if (slot->detailBusy || !slot->detailReady || !slot->sourcePicture || !detailVisible(slot))
        return;
    CGSize size = backingPixels(slot);
    id original = slot->sourcePicture;
    CGImageRef image = (__bridge CGImageRef)original;
    double sx = size.width / CGImageGetWidth(image), sy = size.height / CGImageGetHeight(image);
    if (size.width < 2 || size.height < 2 || size.width > 4096 || size.height > 4096 ||
        size.width * size.height > 8847360 || (fabs(sx - 1) < .01 && fabs(sy - 1) < .01)) {
        showPicture(slot, original);
        return;
    }

    // At most one render per panel can be in flight. Subsequent submissions
    // replace sourcePicture, including when another panel shares the queue.
    NSUInteger revision = slot->pictureRevision;
    slot->detailBusy = YES;
    dispatch_async(detailQueue(), ^{
        @autoreleasepool {
            id result = scaledPicture((__bridge CGImageRef)original, size, sx, sy);
            dispatch_async(dispatch_get_main_queue(), ^{
                slot->detailBusy = NO;
                if (!slot->detailReady || !detailVisible(slot))
                    return;
                if (revision == slot->pictureRevision && CGSizeEqualToSize(size, backingPixels(slot))) {
                    // Present completed work in order even under sustained motion.
                    // Discarding every frame with a newer arrival starves scrolling.
                    showPicture(slot, result ?: slot->sourcePicture);
                    if (!result || original == slot->sourcePicture)
                        return;
                }
                renderLatest(slot);
            });
        }
    });
}

static void stillDetail(MDSurface *slot) {
    cancelDetail(slot);
    if (!slot->sourcePicture || slot->view.phase != MD_WINDOW)
        return;
    NSUInteger revision = slot->pictureRevision;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 115 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (revision != slot->pictureRevision || !detailVisible(slot))
            return;
        slot->detailReady = YES;
        renderLatest(slot);
    });
}

static void presentSource(MDSurface *slot, CGImageRef img) {
    BOOL first = !slot->sourcePicture;
    slot->sourcePicture = (__bridge id)img;
    if (slot->detailReady) {
        renderLatest(slot);
        return;
    }
    showPicture(slot, slot->sourcePicture);
    if (first)
        stillDetail(slot);
}
