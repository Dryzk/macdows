// Only included in the opt-in two-computer integration fixture.
// AppKit owns this editor and draws its own view hierarchy to a bitmap.
// No use of screen capture or Accessibility for external applications.
static NSWindow *labEditor;
static NSTextView *field;
static NSMutableData *labBuffer;

MdSource md_lab_window(void) {
    @autoreleasepool {
        labEditor =
            [[NSWindow alloc] initWithContentRect:NSMakeRect(310, 230, 650, 340)
                                        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                  NSWindowStyleMaskResizable
                                          backing:NSBackingStoreBuffered
                                            defer:NO];
        labEditor.title = @"Macdows · AppKit";
        labEditor.releasedWhenClosed = NO;
        labEditor.animationBehavior = NSWindowAnimationBehaviorNone;
        labEditor.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        NSView *content = labEditor.contentView;
        field = [[NSTextView alloc] initWithFrame:content.bounds];
        field.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        field.textContainerInset = NSMakeSize(15, 24);
        field.font = [NSFont systemFontOfSize:19];
        field.automaticQuoteSubstitutionEnabled = NO;
        field.automaticSpellingCorrectionEnabled = NO;
        field.textColor = NSColor.blackColor;
        field.backgroundColor = NSColor.whiteColor;
        field.richText = NO;
        field.editable = YES;
        [content addSubview:field];
        [labEditor orderFrontRegardless];
        [labEditor display];
        return (MdSource){(unsigned)labEditor.windowNumber,
                          (unsigned)NSProcessInfo.processInfo.processIdentifier};
    }
}

int md_lab_position(MdRect r, int mode) {
    @autoreleasepool {
        if (!labEditor.isVisible)
            return 0;
        if (mode == MD_PARK) {
            MdRect space;
            if (!md_auxiliary(&space))
                return 0;
            r.x = space.x + 10;
            r.y = space.y + 50;
        }
        [labEditor setFrame:nsRect(r) display:YES animate:NO];
        if (mode != MD_FOLLOW) {
            NSRect f = labEditor.frame;
            fprintf(stderr, "AppKit frame mode=%d, requested (%d %d %d %d), actual (%g %g %g %g)\n",
                    mode, r.x, r.y, r.w, r.h, f.origin.x, desktopHeight() - NSMaxY(f), f.size.width,
                    f.size.height);
        }
        return 1;
    }
}

int md_lab_text(const char *utf8) {
    @autoreleasepool {
        NSString *text = [NSString stringWithUTF8String:utf8];
        [field insertText:text replacementRange:NSMakeRange(field.string.length, 0)];
        [field displayIfNeeded];
        return [field.string containsString:text];
    }
}

int md_lab_capture(MdPixels *p) {
    @autoreleasepool {
        NSView *frame = labEditor.contentView.superview;
        NSRect r = frame.bounds;
        if (!frame || r.size.width < 1 || r.size.height < 1)
            return 0;
        [frame layoutSubtreeIfNeeded];
        NSBitmapImageRep *rep = [frame bitmapImageRepForCachingDisplayInRect:r];
        if (!rep)
            return 0;
        [frame cacheDisplayInRect:r toBitmapImageRep:rep];
        CGImageRef image = rep.CGImage;
        if (!image)
            return 0;
        int w = (int)CGImageGetWidth(image), h = (int)CGImageGetHeight(image);
        if (w <= 0 || h <= 0 || w > 4096 || h > 4096)
            return 0;
        labBuffer = [NSMutableData dataWithLength:(NSUInteger)w * h * 4];
        CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef context =
            CGBitmapContextCreate(labBuffer.mutableBytes, w, h, 8, w * 4, srgb,
                                  kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
        CGColorSpaceRelease(srgb);
        if (!context)
            return 0;
        CGContextDrawImage(context, CGRectMake(0, 0, w, h), image);
        CGContextRelease(context);
        *p = (MdPixels){labBuffer.bytes, w, h, w * 4};
        return 1;
    }
}
