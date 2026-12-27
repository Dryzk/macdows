#pragma once
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>

// Optional exact AX-to-Quartz match. Failure must never select an unrelated window.
static CGWindowID nativeNumber(AXUIElementRef window) {
    typedef AXError (*GetID)(AXUIElementRef, CGWindowID *);
    static GetID get;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        get = (GetID)dlsym(RTLD_DEFAULT, "_AXUIElementGetWindow");
    });
    CGWindowID n = 0;
    return get && get(window, &n) == kAXErrorSuccess ? n : 0;
}
