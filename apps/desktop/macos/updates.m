#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

// GPUI invokes application menu actions on the main thread. Do not initialize
// the updater (or contact a feed) before an explicit request from the user.
void rread_check_updates(void) {
    NSCAssert(NSThread.isMainThread, @"Requires the AppKit thread");
    static SPUStandardUpdaterController *controller;
    if (!controller) {
        controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:NO
                                                                  updaterDelegate:nil
                                                               userDriverDelegate:nil];
        NSError *error = nil;
        if (![controller.updater startUpdater:&error]) {
            controller = nil;
            if (error) [NSApp presentError:error];
            return;
        }
    }
    if (controller.updater.canCheckForUpdates) {
        [controller checkForUpdates:nil];
    }
}
