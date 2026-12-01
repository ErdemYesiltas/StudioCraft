#import <Foundation/Foundation.h>
#import <CoreText/CoreText.h>
#include <stdlib.h>
#include <string.h>

// The fonts installed on this Mac, one JSON object per face:
// [{"path": "...", "family": "...", "style": "...", "postscriptName": "..."}].
// A collection file (.ttc) yields one entry per face, all with its path. The caller frees the string
// with studio_string_free.
char *studio_system_fonts(void) {
    @autoreleasepool {
        NSArray *urls = CFBridgingRelease(CTFontManagerCopyAvailableFontURLs());
        NSMutableArray *faces = [NSMutableArray array];
        for (NSURL *url in urls) {
            if (!url.isFileURL) continue;
            NSArray *descriptors = CFBridgingRelease(CTFontManagerCreateFontDescriptorsFromURL((__bridge CFURLRef)url));
            for (id item in descriptors) {
                CTFontDescriptorRef descriptor = (__bridge CTFontDescriptorRef)item;
                NSString *family = CFBridgingRelease(CTFontDescriptorCopyAttribute(descriptor, kCTFontFamilyNameAttribute));
                NSString *style = CFBridgingRelease(CTFontDescriptorCopyAttribute(descriptor, kCTFontStyleNameAttribute));
                NSString *name = CFBridgingRelease(CTFontDescriptorCopyAttribute(descriptor, kCTFontNameAttribute));
                // Families named with a leading dot are the system's private UI faces.
                if (family.length == 0 || name.length == 0 || [family hasPrefix:@"."]) continue;
                [faces addObject:@{ @"path": url.path, @"family": family, @"style": style ?: @"Regular", @"postscriptName": name }];
            }
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:faces options:0 error:nil];
        if (!json) return NULL;
        char *out = malloc(json.length + 1);
        if (!out) return NULL;
        memcpy(out, json.bytes, json.length);
        out[json.length] = 0;
        return out;
    }
}
