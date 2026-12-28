#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreText/CoreText.h>

// On recent macOS releases PingFang is a system-managed font asset.
// Resolve its current location and face in the collection, never copy it
// into the application or assume a stable asset directory or TTC index.
int md_chinese_font(char *path, int capacity) {
    @autoreleasepool {
        NSString *name = @"PingFangSC-Regular";
        NSFont *font = [NSFont fontWithName:name size:16];
        if (!font || !path || capacity <= 0)
            return -1;
        NSURL *url =
            CFBridgingRelease(CTFontCopyAttribute((__bridge CTFontRef)font, kCTFontURLAttribute));
        if (!url.isFileURL || ![url getFileSystemRepresentation:path maxLength:capacity])
            return -1;
        NSArray *faces =
            CFBridgingRelease(CTFontManagerCreateFontDescriptorsFromURL((__bridge CFURLRef)url));
        for (NSUInteger i = 0; i < faces.count; i++) {
            NSString *face = CFBridgingRelease(CTFontDescriptorCopyAttribute(
                (__bridge CTFontDescriptorRef)faces[i], kCTFontNameAttribute));
            if ([name isEqualToString:face])
                return (int)i;
        }
        return -1;
    }
}

int md_access(void) {
    return AXIsProcessTrusted();
}

int md_screen(void) {
    return CGPreflightScreenCaptureAccess();
}

void md_request_screen(void) {
    CGRequestScreenCaptureAccess();
}

void md_request_access(void) {
    NSDictionary *opts = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @YES};
    AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);
}

int md_unlocked(void) {
    @autoreleasepool {
        NSDictionary *state = CFBridgingRelease(CGSessionCopyCurrentDictionary());
        return state && [state[(__bridge NSString *)kCGSessionOnConsoleKey] boolValue] &&
               [state[(__bridge NSString *)kCGSessionLoginDoneKey] boolValue] &&
               ![state[@"CGSSessionScreenIsLocked"] boolValue];
    }
}
