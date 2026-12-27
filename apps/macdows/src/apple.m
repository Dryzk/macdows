#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>

int md_access(void) { return AXIsProcessTrusted(); }
int md_screen(void) { return CGPreflightScreenCaptureAccess(); }
void md_request_screen(void) { CGRequestScreenCaptureAccess(); }
void md_request_access(void) {
    NSDictionary *opts=@{(__bridge NSString *)kAXTrustedCheckOptionPrompt:@YES};
    AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);
}
int md_unlocked(void){
    @autoreleasepool{
        NSDictionary *state=CFBridgingRelease(CGSessionCopyCurrentDictionary());
        return state && [state[(__bridge NSString *)kCGSessionOnConsoleKey] boolValue] &&
          [state[(__bridge NSString *)kCGSessionLoginDoneKey] boolValue] &&
          ![state[@"CGSSessionScreenIsLocked"] boolValue];
    }
}
