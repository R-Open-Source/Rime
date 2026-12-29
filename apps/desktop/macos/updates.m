#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

// This code is linked only for releases configured with a signed appcast.
static SPUStandardUpdaterController *controller;

void rime_start_updates(void) {
    NSCAssert(NSThread.isMainThread, @"Requires the AppKit thread");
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
}

void rime_check_updates(void) {
    rime_start_updates();
    if (controller.updater.canCheckForUpdates) {
        [controller checkForUpdates:nil];
    }
}
