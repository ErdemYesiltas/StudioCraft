#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

@interface StudioView : WKWebView <WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate, WKScriptMessageHandler>
@property(nonatomic, copy) NSString *failure;
// The page's own word that it has unsaved changes (window.webkit.messageHandlers.studiocraft).
@property(nonatomic) BOOL dirty;
@property(nonatomic) BOOL readme;
@property(nonatomic) BOOL openingDocument;
@property(nonatomic) BOOL importingSpine;
@property(nonatomic, strong) NSURL *spineImportDirectory;
@property(nonatomic, strong) NSURL *projectFolder;
@property(nonatomic, strong) NSURL *craftOrigin;
// Each download's staging URL, final URL and the file name the page suggested.
@property(nonatomic, strong) NSMapTable<WKDownload *, NSArray *> *pendingDownloads;
@end

static NSArray<NSURL *> *studio_export_spine(NSURL *project, NSURL **directory, NSString **message) {
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *executable = nil;
    for (NSURL *applications in [files URLsForDirectory:NSApplicationDirectory inDomains:NSLocalDomainMask | NSUserDomainMask]) {
        NSURL *candidate = [applications URLByAppendingPathComponent:@"Spine.app/Contents/MacOS/Spine"];
        if ([files isExecutableFileAtPath:candidate.path]) {
            executable = candidate;
            break;
        }
    }
    if (!executable) {
        *message = @"Install Spine in Applications, or export the project as Spine 4.2 JSON and open the exported files.";
        return nil;
    }

    NSString *template = [NSTemporaryDirectory() stringByAppendingPathComponent:@"spine-studio-XXXXXXXX"];
    char *path = strdup(template.fileSystemRepresentation);
    if (path && mkdtemp(path)) {
        *directory = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:YES relativeToURL:nil];
    }
    free(path);
    if (!*directory) {
        *message = @"Could not create a temporary folder for the Spine export.";
        return nil;
    }

    NSTask *export = [NSTask new];
    export.executableURL = executable;
    export.currentDirectoryURL = project.URLByDeletingLastPathComponent;
    export.arguments = @[@"-u", @"4.2.xx", @"-i", project.path, @"-o",
        [(*directory).path stringByAppendingString:@"/"], @"-e", @"json+pack"];
    export.standardOutput = NSFileHandle.fileHandleWithNullDevice;
    export.standardError = NSFileHandle.fileHandleWithNullDevice;
    if ([export launchAndReturnError:nil]) {
        [export waitUntilExit];
        if (export.terminationStatus == 0) {
            NSArray<NSURL *> *entries = [files contentsOfDirectoryAtURL:*directory includingPropertiesForKeys:nil
                options:NSDirectoryEnumerationSkipsHiddenFiles error:nil];
            NSMutableArray<NSURL *> *result = [NSMutableArray array];
            NSUInteger skeletons = 0;
            NSUInteger atlases = 0;
            for (NSURL *entry in entries) {
                NSString *extension = entry.pathExtension.lowercaseString;
                if ([extension isEqualToString:@"json"]) skeletons++;
                else if ([extension isEqualToString:@"atlas"]) atlases++;
                else if (![extension isEqualToString:@"png"]) continue;
                [result addObject:entry];
            }
            if (skeletons == 1 && atlases <= 1) return result;
            if (skeletons > 1 || atlases > 1) {
                *message = @"This project exported multiple skeletons or atlases. Export one skeleton and its textures in Spine 4.2, then open those files.";
                return nil;
            }
        }
    }
    *message = @"Spine 4.2 could not export this project. Open it in Spine 4.2 to check its version and source images, then try again or export JSON there.";
    return nil;
}

@implementation StudioView
- (void)webView:(WKWebView *)view didStartProvisionalNavigation:(WKNavigation *)navigation {
    self.failure = nil;
    self.dirty = NO;
}
- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    // Only the Craft app's own page, never a frame or another origin, may say it has unsaved work.
    WKSecurityOrigin *origin = message.frameInfo.securityOrigin;
    if (!message.frameInfo.isMainFrame || !self.craftOrigin || ![origin.host isEqualToString:self.craftOrigin.host]
        || origin.port != self.craftOrigin.port.integerValue) return;
    NSDictionary *body = [message.body isKindOfClass:NSDictionary.class] ? message.body : nil;
    id dirty = body[@"dirty"];
    if ([dirty isKindOfClass:NSNumber.class]) self.dirty = [dirty boolValue];
}
// Tells the page whether a download it started was saved, so a cancelled save panel never counts as saved.
- (void)reportDownload:(NSString *)name saved:(BOOL)saved {
    if (!self.craftOrigin) return;
    [self callAsyncJavaScript:@"dispatchEvent(new CustomEvent('studiocraft-download', {detail: {name, saved}}));"
        arguments:@{@"name": name ?: @"", @"saved": @(saved)} inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:nil];
}
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    if (error.code != NSURLErrorCancelled) self.failure = error.localizedDescription;
}
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    if (error.code != NSURLErrorCancelled) self.failure = error.localizedDescription;
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    self.failure = @"Sekmenin WebKit işlemi sonlandı.";
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    NSURL *url = action.request.URL;
    if (self.readme) {
        if ([url.scheme isEqualToString:@"about"] && [url.absoluteString hasPrefix:@"about:blank"]
            && action.targetFrame.isMainFrame) {
            decisionHandler(WKNavigationActionPolicyAllow);
        } else {
            if (action.navigationType == WKNavigationTypeLinkActivated && url.host &&
                !url.user && !url.password &&
                ([url.scheme isEqualToString:@"https"] || [url.scheme isEqualToString:@"http"])) {
                [NSWorkspace.sharedWorkspace openURL:url];
            }
            decisionHandler(WKNavigationActionPolicyCancel);
        }
        return;
    }
    if (action.shouldPerformDownload) {
        decisionHandler(WKNavigationActionPolicyDownload);
    } else if (self.craftOrigin && action.targetFrame.isMainFrame &&
               ![url.scheme isEqualToString:@"blob"] &&
               !([url.scheme isEqual:self.craftOrigin.scheme] &&
                 [url.host isEqual:self.craftOrigin.host] && [url.port isEqual:self.craftOrigin.port])) {
        if (action.navigationType == WKNavigationTypeLinkActivated &&
            [@[@"https", @"http"] containsObject:url.scheme ?: @""]) {
            [NSWorkspace.sharedWorkspace openURL:url];
        }
        decisionHandler(WKNavigationActionPolicyCancel);
    } else {
        decisionHandler(WKNavigationActionPolicyAllow);
    }
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))decisionHandler {
    decisionHandler(response.canShowMIMEType || !response.forMainFrame ?
                    WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyDownload);
}
- (void)webView:(WKWebView *)view navigationAction:(WKNavigationAction *)action didBecomeDownload:(WKDownload *)download {
    download.delegate = self;
}
- (void)webView:(WKWebView *)view navigationResponse:(WKNavigationResponse *)response didBecomeDownload:(WKDownload *)download {
    download.delegate = self;
}
- (void)download:(WKDownload *)download decideDestinationUsingResponse:(NSURLResponse *)response
    suggestedFilename:(NSString *)suggestedName completionHandler:(void (^)(NSURL *))completionHandler {
    NSSavePanel *panel = [NSSavePanel savePanel];
    panel.directoryURL = self.projectFolder;
    panel.nameFieldStringValue = suggestedName.lastPathComponent ?: @"Dosya";
    NSWindow *window = self.window;
    NSString *suggested = suggestedName.lastPathComponent ?: @"";
    if (!window || window.attachedSheet) {
        completionHandler(nil);
        [self reportDownload:suggested saved:NO];
        return;
    }
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) {
            completionHandler(nil);
            [self reportDownload:suggested saved:NO];
            return;
        }
        // WebKit requires a destination that does not already exist. Rename
        // only after it finishes, including when the save panel confirmed replacement.
        NSURL *final = panel.URL;
        NSString *name = [@".studiocraft-" stringByAppendingString:NSUUID.UUID.UUIDString];
        NSURL *staging = [final.URLByDeletingLastPathComponent URLByAppendingPathComponent:name];
        [self.pendingDownloads setObject:@[staging, final, suggested] forKey:download];
        completionHandler(staging);
    }];
}
- (void)downloadDidFinish:(WKDownload *)download {
    NSArray *paths = [self.pendingDownloads objectForKey:download];
    BOOL saved = paths != nil;
    if (paths && rename([paths[0] fileSystemRepresentation], [paths[1] fileSystemRepresentation]) != 0) {
        self.failure = @"Dosya proje konumuna kaydedilemedi.";
        [NSFileManager.defaultManager removeItemAtURL:paths[0] error:nil];
        saved = NO;
    }
    [self.pendingDownloads removeObjectForKey:download];
    if (paths) [self reportDownload:paths[2] saved:saved];
}
- (void)download:(WKDownload *)download didFailWithError:(NSError *)error resumeData:(NSData *)data {
    NSArray *paths = [self.pendingDownloads objectForKey:download];
    NSURL *staging = paths.firstObject;
    if (staging) [NSFileManager.defaultManager removeItemAtURL:staging error:nil];
    [self.pendingDownloads removeObjectForKey:download];
    if (paths) [self reportDownload:paths[2] saved:NO];
    if (error.code != NSURLErrorCancelled) self.failure = error.localizedDescription;
}
- (void)webView:(WKWebView *)view runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))completionHandler {
    NSWindow *window = self.window;
    if (!window || window.attachedSheet || self.importingSpine) {
        completionHandler(nil);
        return;
    }
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.directoryURL = self.projectFolder;
    panel.canChooseDirectories = parameters.allowsDirectories;
    panel.canChooseFiles = !parameters.allowsDirectories;
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection;
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        NSArray<NSURL *> *selection = result == NSModalResponseOK ? panel.URLs : nil;
        NSURL *project = selection.firstObject;
        if (selection.count != 1 || ![project.pathExtension.lowercaseString isEqualToString:@"spine"]
            || !frame.isMainFrame || !self.craftOrigin) {
            completionHandler(selection);
            return;
        }
        self.importingSpine = YES;
        [self evaluateJavaScript:
            @"if (document.querySelector('meta[name=studiocraft-document-import][content=spine]')) {"
             "  dispatchEvent(new CustomEvent('spine-studio-import', {detail:{busy:true}})); true;"
             "} else { false; }"
            completionHandler:^(id authorized, NSError *error) {
            if (error || ![authorized isEqual:@YES]) {
                self.importingSpine = NO;
                completionHandler(selection);
                return;
            }
            dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
                NSURL *directory = nil;
                NSString *message = nil;
                NSArray<NSURL *> *files = studio_export_spine(project, &directory, &message);
                dispatch_async(dispatch_get_main_queue(), ^{
                    NSFileManager *manager = NSFileManager.defaultManager;
                    // WebKit reads the selected URLs after the completion handler returns.
                    if (files && self.superview) {
                        if (self.spineImportDirectory) [manager removeItemAtURL:self.spineImportDirectory error:nil];
                        self.spineImportDirectory = directory;
                    } else if (directory) {
                        [manager removeItemAtURL:directory error:nil];
                    }
                    [self callAsyncJavaScript:
                        @"dispatchEvent(new CustomEvent('spine-studio-import', {detail:{busy:false,error:message}}));"
                        arguments:@{@"message": message ?: @""} inFrame:nil inContentWorld:WKContentWorld.pageWorld
                        completionHandler:^(__unused id value, __unused NSError *scriptError) {
                            self.importingSpine = NO;
                            completionHandler(self.superview ? files : nil);
                        }];
                });
            });
        }];
    }];
}
- (void)webView:(WKWebView *)view runJavaScriptConfirmPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))completionHandler {
    NSWindow *window = self.window;
    if (!window || window.attachedSheet || !frame.isMainFrame || !self.craftOrigin) {
        completionHandler(NO);
        return;
    }
    NSAlert *alert = [NSAlert new];
    alert.messageText = message;
    [alert addButtonWithTitle:@"OK"];
    [alert addButtonWithTitle:@"Cancel"];
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        completionHandler(response == NSAlertFirstButtonReturn);
    }];
}
- (WKWebView *)webView:(WKWebView *)view createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
  forNavigationAction:(WKNavigationAction *)action windowFeatures:(WKWindowFeatures *)features {
    if (!self.readme && !action.targetFrame) [view loadRequest:action.request];
    return nil;
}
@end

static NSURL *studio_folder_url(const char *folder) {
    return folder ? [NSURL fileURLWithFileSystemRepresentation:folder isDirectory:YES relativeToURL:nil] : nil;
}

void *studio_web_new(void *parent, const char *location, bool local, uint64_t workspace) {
    NSView *root = (__bridge NSView *)parent;
    if (!root) return NULL;
    NSString *value = [NSString stringWithUTF8String:location];
    NSURL *url = local ? [NSURL fileURLWithPath:value] : [NSURL URLWithString:value];
    if (!url) return NULL;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    if (workspace) {
        NSString *identifier = [NSString stringWithFormat:@"6DB52045-0CAB-41E7-%04llX-%012llX",
            (unsigned long long)(workspace >> 48), (unsigned long long)(workspace & 0xffffffffffff)];
        if (getenv("STUDIOCRAFT_STATE_PATH")) {
            config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
        } else if (@available(macOS 14.0, *)) {
            config.websiteDataStore = [WKWebsiteDataStore dataStoreForIdentifier:[[NSUUID alloc] initWithUUIDString:identifier]];
        } else {
            config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
        }
    }
    if (workspace) {
        NSString *observeDrops =
            @"const add = EventTarget.prototype.addEventListener;"
             "EventTarget.prototype.addEventListener = function(type, listener, options) {"
             "  const result = add.call(this, type, listener, options);"
             "  if (type === 'drop' && (this === window || this === document || this instanceof HTMLCanvasElement)) {"
             "    document.documentElement.dataset.studioCraftDropReady = '1';"
             "  }"
             "  return result;"
             "};";
        WKUserScript *script = [[WKUserScript alloc] initWithSource:observeDrops
            injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES];
        [config.userContentController addUserScript:script];
    }
    StudioView *view = [[StudioView alloc] initWithFrame:NSZeroRect configuration:config];
    view.craftOrigin = workspace ? url : nil;
    // Removed in studio_web_drop: the controller holds the view strongly.
    if (workspace) [config.userContentController addScriptMessageHandler:view name:@"studiocraft"];
    view.pendingDownloads = [NSMapTable strongToStrongObjectsMapTable];
    view.hidden = YES;
    view.navigationDelegate = view;
    view.UIDelegate = view;
    [root addSubview:view positioned:NSWindowAbove relativeTo:nil];
    if (local) {
        [view loadFileURL:url allowingReadAccessToURL:url.URLByDeletingLastPathComponent];
    } else {
        [view loadRequest:[NSURLRequest requestWithURL:url]];
    }
    return (__bridge_retained void *)view;
}

void *studio_readme_new(void *parent, const char *html) {
    NSView *root = (__bridge NSView *)parent;
    NSString *document = [NSString stringWithUTF8String:html];
    if (!root || !document) return NULL;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    config.defaultWebpagePreferences.allowsContentJavaScript = NO;
    StudioView *view = [[StudioView alloc] initWithFrame:NSZeroRect configuration:config];
    view.readme = YES;
    view.hidden = YES;
    view.navigationDelegate = view;
    view.UIDelegate = view;
    [root addSubview:view positioned:NSWindowAbove relativeTo:nil];
    [view loadHTMLString:document baseURL:nil];
    return (__bridge_retained void *)view;
}

void studio_web_folder(void *handle, const char *folder) {
    StudioView *view = (__bridge StudioView *)handle;
    view.projectFolder = studio_folder_url(folder);
}

static void studio_deliver_document(StudioView *target, NSString *encoded, NSString *filename, int attempts) {
    __weak StudioView *weakView = target;
    if (target.loading || !target.URL.host) {
        if (attempts <= 0) {
            target.openingDocument = NO;
            target.failure = @"Craft editörü yüklenemedi. Sekmeyi yeniden açıp dene.";
            return;
        }
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            StudioView *current = weakView;
            if (current) studio_deliver_document(current, encoded, filename, attempts - 1);
        });
        return;
    }
    NSString *script =
        @"if (location.origin !== origin) return false;"
         "for (let attempt = 0; attempt < 150; attempt++) {"
         "  const target = document.querySelector('canvas') || document.body;"
         "  if (target && document.documentElement.dataset.studioCraftDropReady) {"
         "    const bytes = Uint8Array.from(atob(encoded), ch => ch.charCodeAt(0));"
         "    const transfer = new DataTransfer();"
         "    transfer.items.add(new File([bytes], filename));"
         "    target.dispatchEvent(new DragEvent('drop', {dataTransfer: transfer, bubbles: true,"
         "        cancelable: true, clientX: -1, clientY: -1}));"
         "    return true;"
         "  }"
         "  await new Promise(resolve => setTimeout(resolve, 100));"
         "}"
         "return false;";
    NSString *origin = [NSString stringWithFormat:@"%@://%@:%@", target.craftOrigin.scheme,
        target.craftOrigin.host, target.craftOrigin.port];
    [target callAsyncJavaScript:script arguments:@{@"encoded": encoded, @"filename": filename, @"origin": origin}
        inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id result, NSError *error) {
            StudioView *current = weakView;
            current.openingDocument = NO;
            if (error || ![result isEqual:@YES]) {
                current.failure = @"Craft editörü dosyayı alamadı. Sekmeyi açıp yeniden dene.";
            }
        }];
}

char *studio_web_open_document(void *handle, const char *path, const char *name) {
    StudioView *view = (__bridge StudioView *)handle;
    if (!view.craftOrigin) return strdup("Bu sekme proje dosyası alamıyor.");
    if (view.openingDocument) return strdup("Önceki dosya hâlâ açılıyor.");
    NSURL *file = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    NSString *filename = [NSString stringWithUTF8String:name] ?: file.lastPathComponent;
    if (!file || !filename) return strdup("Dosya konumu okunamadı.");
    view.openingDocument = YES;
    __weak StudioView *weakView = view;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        const NSUInteger limit = 32 * 1024 * 1024;
        NSError *readError = nil;
        NSFileHandle *input = [NSFileHandle fileHandleForReadingFromURL:file error:&readError];
        NSData *data = [input readDataUpToLength:limit + 1 error:&readError];
        [input closeAndReturnError:nil];
        NSString *encoded = data.length <= limit ? [data base64EncodedStringWithOptions:0] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            StudioView *target = weakView;
            if (!target) return;
            if (!encoded) {
                target.openingDocument = NO;
                if (data.length > limit) {
                    target.failure = @"Sekmede açmak için dosyanın en fazla 32 MB olması gerekir.";
                } else {
                    target.failure = readError.localizedDescription ?: @"Dosya okunamadı.";
                }
                return;
            }
            studio_deliver_document(target, encoded, filename, 150);
        });
    });
    return NULL;
}

void studio_web_place(void *handle, double x, double y, double width, double height, bool visible) {
    StudioView *view = (__bridge StudioView *)handle;
    NSView *root = view.superview;
    if (visible) {
        if (!root.isFlipped) y = NSHeight(root.bounds) - y - height;
        NSRect frame = NSMakeRect(x, y, width, height);
        if (!NSEqualRects(view.frame, frame)) view.frame = frame;
    }
    if (!visible && !view.hidden) {
        NSResponder *responder = view.window.firstResponder;
        if ([responder isKindOfClass:NSView.class] && [(NSView *)responder isDescendantOf:view]) {
            [view.window makeFirstResponder:root];
        }
    }
    view.hidden = !visible;
}

void studio_web_action(void *handle, int action) {
    StudioView *view = (__bridge StudioView *)handle;
    if (action == 0) [view goBack];
    if (action == 1) [view reload];
    if (action == 2) [view goForward];
}

char *studio_web_error(void *handle) {
    StudioView *view = (__bridge StudioView *)handle;
    return view.failure ? strdup(view.failure.UTF8String) : NULL;
}

void studio_web_drop(void *handle) {
    StudioView *view = (__bridge_transfer StudioView *)handle;
    [view.configuration.userContentController removeScriptMessageHandlerForName:@"studiocraft"];
    if (view.spineImportDirectory) {
        [NSFileManager.defaultManager removeItemAtURL:view.spineImportDirectory error:nil];
    }
    if (view.window.firstResponder && [view.window.firstResponder isKindOfClass:NSView.class] &&
        [(NSView *)view.window.firstResponder isDescendantOf:view]) {
        [view.window makeFirstResponder:view.superview];
    }
    for (WKDownload *download in view.pendingDownloads.keyEnumerator) {
        NSURL *staging = [view.pendingDownloads objectForKey:download].firstObject;
        [download cancel:^(__unused NSData *data) {
            [NSFileManager.defaultManager removeItemAtURL:staging error:nil];
        }];
    }
    [view removeFromSuperview];
}

char *studio_pick(int kind, const char *folder) {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.directoryURL = studio_folder_url(folder);
    panel.canChooseDirectories = NO;
    panel.canChooseFiles = YES;
    panel.allowsMultipleSelection = NO;
    if (kind == 0) {
        panel.allowedContentTypes = @[UTTypeApplicationBundle];
    } else if (kind == 1) {
        panel.allowedContentTypes = @[UTTypeHTML];
    } else if (kind == 2) {
        panel.allowedContentTypes = @[UTTypeJSON];
    }
    if ([panel runModal] != NSModalResponseOK) return NULL;
    return strdup(panel.URL.fileSystemRepresentation);
}

bool studio_pick_folder(void *parent, const char *folder, void *context,
                        void (*complete)(void *, const char *)) {
    NSView *view = (__bridge NSView *)parent;
    NSWindow *window = view.window;
    if (!window || window.attachedSheet) return false;

    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.title = @"Proje klasörünü seç";
    panel.prompt = @"Seç";
    panel.directoryURL = studio_folder_url(folder);
    panel.canChooseDirectories = YES;
    panel.canChooseFiles = NO;
    panel.canCreateDirectories = YES;
    panel.allowsMultipleSelection = NO;
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        const char *path = result == NSModalResponseOK ? panel.URL.fileSystemRepresentation : NULL;
        complete(context, path);
    }];
    return true;
}

void studio_string_free(char *value) { free(value); }

bool studio_app_running(const char *bundle_path) {
    @autoreleasepool {
        NSString *target = [[NSFileManager.defaultManager stringWithFileSystemRepresentation:bundle_path
            length:strlen(bundle_path)] stringByResolvingSymlinksInPath];
        for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
            if ([app.bundleURL.path.stringByResolvingSymlinksInPath isEqualToString:target] && !app.terminated) {
                return true;
            }
        }
        return false;
    }
}

char *studio_trash_app(const char *bundle_path) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:bundle_path isDirectory:YES relativeToURL:nil];
        NSError *error = nil;
        if ([NSFileManager.defaultManager trashItemAtURL:url resultingItemURL:nil error:&error]) {
            return NULL;
        }
        return strdup(error.localizedDescription.UTF8String ?: "Uygulama Çöp Sepeti’ne taşınamadı.");
    }
}

bool studio_web_dirty(void *handle) {
    return ((__bridge StudioView *)handle).dirty;
}

// Asks the page to save; it answers with a download (and a save panel).
void studio_web_request_save(void *handle) {
    StudioView *view = (__bridge StudioView *)handle;
    [view evaluateJavaScript:@"dispatchEvent(new CustomEvent('studiocraft-save')); true;" completionHandler:nil];
}

// Unsaved changes, as a sheet on the tab's window: 2 = save, 1 = close without saving, 0 = cancel.
bool studio_web_confirm_close(void *handle, const char *message, const char *info, const char *save,
                              const char *discard, const char *cancel, void *context, void (*complete)(void *, int)) {
    StudioView *view = (__bridge StudioView *)handle;
    NSWindow *window = view.window;
    if (!window || window.attachedSheet) return false;
    NSAlert *alert = [NSAlert new];
    alert.alertStyle = NSAlertStyleWarning;
    alert.messageText = [NSString stringWithUTF8String:message] ?: @"";
    alert.informativeText = [NSString stringWithUTF8String:info] ?: @"";
    [alert addButtonWithTitle:[NSString stringWithUTF8String:save] ?: @"Save"];
    NSButton *discardButton = [alert addButtonWithTitle:[NSString stringWithUTF8String:discard] ?: @"Don't Save"];
    NSButton *cancelButton = [alert addButtonWithTitle:[NSString stringWithUTF8String:cancel] ?: @"Cancel"];
    discardButton.hasDestructiveAction = YES;
    cancelButton.keyEquivalent = @"\e";
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        complete(context, response == NSAlertFirstButtonReturn ? 2 : response == NSAlertSecondButtonReturn ? 1 : 0);
    }];
    return true;
}
