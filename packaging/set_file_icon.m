#import <AppKit/AppKit.h>
#include <stdio.h>

int main(int argc, const char *argv[]) {
    if (argc != 3) {
        fprintf(stderr, "Usage: set-file-icon FILE IMAGE\n");
        return 2;
    }

    @autoreleasepool {
        NSString *file = [NSString stringWithUTF8String:argv[1]];
        NSString *imagePath = [NSString stringWithUTF8String:argv[2]];
        NSImage *image = [[NSImage alloc] initWithContentsOfFile:imagePath];
        if (image == nil || ![NSWorkspace.sharedWorkspace setIcon:image forFile:file options:0]) {
            fprintf(stderr, "Could not set the Finder icon for %s\n", argv[1]);
            return 1;
        }
    }

    return 0;
}
