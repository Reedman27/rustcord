// SPDX-License-Identifier: GPL-2.0-only
#import "WMX11Watcher.h"
#import "WMX11.h"
#include "WMGameDetect.h"
#include <X11/Xatom.h>
#include <X11/Xutil.h>
#include <X11/extensions/Xrandr.h>
#include <poll.h>
#include <string.h>
#include <stdlib.h>
#include <time.h>

NSString *const WMForegroundIsGameKey = @"game";
NSString *const WMForegroundVerdictKey = @"verdict";
NSString *const WMForegroundClassKey = @"class";
NSString *const WMForegroundMonitorKey = @"monitor";

#define WM_MAX_MONITORS 16

BOOL WMParseHotkey(NSString *spec, unsigned int *modifiers, KeySym *keysym)
{
    if (![spec isKindOfClass:[NSString class]] || [spec length] == 0) return NO;
    unsigned int mask = 0;
    KeySym sym = NoSymbol;
    NSArray *parts = [[spec stringByReplacingOccurrencesOfString:@" " withString:@""]
        componentsSeparatedByString:@"+"];
    for (NSUInteger i = 0; i < [parts count]; i++) {
        NSString *part = [parts objectAtIndex:i];
        NSString *lower = [part lowercaseString];
        BOOL last = (i + 1 == [parts count]);
        if (!last) {
            if ([lower isEqualToString:@"ctrl"] || [lower isEqualToString:@"control"]) mask |= ControlMask;
            else if ([lower isEqualToString:@"alt"] || [lower isEqualToString:@"mod1"]) mask |= Mod1Mask;
            else if ([lower isEqualToString:@"shift"]) mask |= ShiftMask;
            else if ([lower isEqualToString:@"super"] || [lower isEqualToString:@"mod4"] ||
                     [lower isEqualToString:@"win"]) mask |= Mod4Mask;
            else return NO;
        } else {
            if ([part length] == 0) return NO;
            sym = XStringToKeysym([part UTF8String]);
            if (sym == NoSymbol) sym = XStringToKeysym([lower UTF8String]);
            if (sym == NoSymbol) return NO;
        }
    }
    if (sym == NoSymbol) return NO;
    if (modifiers) *modifiers = mask;
    if (keysym) *keysym = sym;
    return YES;
}

typedef struct {
    char name[64];
    KeyCode keycode;
    unsigned int modifiers;
} WMGrabbedKey;

@interface WMX11Watcher (Thread)
- (void)_threadMain;
- (BOOL)_isStopping;
- (void)_deliverHotkey:(NSString *)name;
- (void)_deliverForeground:(NSDictionary *)info;
@end

static void *WMWatcherEntry(void *context)
{
    NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
    [(WMX11Watcher *)context _threadMain];
    [pool drain];
    return NULL;
}

static double WMNow(void)
{
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
}

static BOOL WMGetWindowProperty(Display *display, Window window, Atom property, Atom type,
    unsigned char **data, unsigned long *count)
{
    Atom actualType = None;
    int actualFormat = 0;
    unsigned long items = 0, after = 0;
    unsigned char *value = NULL;
    *data = NULL;
    *count = 0;
    if (XGetWindowProperty(display, window, property, 0, 1024, False, type, &actualType,
            &actualFormat, &items, &after, &value) != Success) return NO;
    if (actualType == None || !value) { if (value) XFree(value); return NO; }
    *data = value;
    *count = items;
    return YES;
}

static BOOL WMHasWMState(Display *display, Window window, Atom wmState)
{
    unsigned char *data = NULL;
    unsigned long count = 0;
    BOOL has = WMGetWindowProperty(display, window, wmState, AnyPropertyType, &data, &count);
    if (data) XFree(data);
    return has;
}

/* Like XmuClientWindow: the first window with WM_STATE at or below `window`. */
static Window WMFindClient(Display *display, Window window, Atom wmState, int depth)
{
    if (WMHasWMState(display, window, wmState)) return window;
    if (depth > 4) return None;
    Window root = None, parent = None, *children = NULL;
    unsigned int count = 0;
    if (!XQueryTree(display, window, &root, &parent, &children, &count)) return None;
    Window found = None;
    for (unsigned int i = count; i > 0 && found == None; i--)
        found = WMFindClient(display, children[i - 1], wmState, depth + 1);
    if (children) XFree(children);
    return found;
}

/* The direct child of root that contains `window`. */
static Window WMTopLevel(Display *display, Window window, Window rootWindow)
{
    Window current = window;
    for (int guard = 0; guard < 64 && current != None; guard++) {
        Window root = None, parent = None, *children = NULL;
        unsigned int count = 0;
        if (!XQueryTree(display, current, &root, &parent, &children, &count)) return None;
        if (children) XFree(children);
        if (parent == rootWindow || parent == None) return current;
        current = parent;
    }
    return None;
}

static int WMQueryMonitors(Display *display, Window root, BOOL hasRandr15, WMRect *monitors)
{
    int count = 0;
    if (hasRandr15) {
        int n = 0;
        XRRMonitorInfo *info = XRRGetMonitors(display, root, True, &n);
        for (int i = 0; info && i < n && count < WM_MAX_MONITORS; i++) {
            monitors[count].x = info[i].x;
            monitors[count].y = info[i].y;
            monitors[count].width = info[i].width;
            monitors[count].height = info[i].height;
            count++;
        }
        if (info) XRRFreeMonitors(info);
    }
    if (count == 0) {
        monitors[0].x = 0;
        monitors[0].y = 0;
        monitors[0].width = DisplayWidth(display, DefaultScreen(display));
        monitors[0].height = DisplayHeight(display, DefaultScreen(display));
        count = 1;
    }
    return count;
}

static const char **WMCStringList(NSArray *strings)
{
    NSUInteger count = [strings count];
    const char **list = (const char **)calloc(count + 1, sizeof(char *));
    if (!list) return NULL;
    NSUInteger used = 0;
    for (NSUInteger i = 0; i < count; i++) {
        id value = [strings objectAtIndex:i];
        if (![value isKindOfClass:[NSString class]] || [value length] == 0) continue;
        list[used++] = strdup([value UTF8String]);
    }
    list[used] = NULL;
    return list;
}

static void WMFreeCStringList(const char **list)
{
    if (!list) return;
    for (size_t i = 0; list[i]; i++) free((void *)list[i]);
    free(list);
}

@implementation WMX11Watcher

- (id)initWithDelegate:(id<WMX11WatcherDelegate>)delegate hotkeys:(NSArray *)hotkeys
          gamePatterns:(NSArray *)gamePatterns ignorePatterns:(NSArray *)ignorePatterns
      fullscreenIsGame:(BOOL)fullscreenIsGame
{
    self = [super init];
    if (self) {
        _delegate = delegate;
        _hotkeys = [(hotkeys ? hotkeys : [NSArray array]) copy];
        _gamePatterns = [(gamePatterns ? gamePatterns : [NSArray array]) copy];
        _ignorePatterns = [(ignorePatterns ? ignorePatterns : [NSArray array]) copy];
        _fullscreenIsGame = fullscreenIsGame;
        pthread_mutex_init(&_mutex, NULL);
    }
    return self;
}

- (void)dealloc
{
    [self stop];
    [_hotkeys release]; [_gamePatterns release]; [_ignorePatterns release];
    [_lastForeground release];
    pthread_mutex_destroy(&_mutex);
    [super dealloc];
}

- (BOOL)start
{
    pthread_mutex_lock(&_mutex);
    if (_started) { pthread_mutex_unlock(&_mutex); return YES; }
    _stopping = NO;
    BOOL ok = pthread_create(&_thread, NULL, WMWatcherEntry, self) == 0;
    _started = ok;
    pthread_mutex_unlock(&_mutex);
    return ok;
}

- (void)stop
{
    pthread_mutex_lock(&_mutex);
    BOOL started = _started;
    _stopping = YES;
    _started = NO;
    pthread_mutex_unlock(&_mutex);
    if (started) pthread_join(_thread, NULL);
}

- (BOOL)_isStopping
{
    pthread_mutex_lock(&_mutex);
    BOOL stopping = _stopping;
    pthread_mutex_unlock(&_mutex);
    return stopping;
}

- (void)setKeepOnTopWindow:(Window)window
{
    pthread_mutex_lock(&_mutex);
    _keepOnTop = window;
    pthread_mutex_unlock(&_mutex);
}

- (void)setOwnWindows:(const Window *)windows count:(int)count
{
    pthread_mutex_lock(&_mutex);
    memset(_ownWindows, 0, sizeof(_ownWindows));
    for (int i = 0; i < count && i < 4; i++) _ownWindows[i] = windows[i];
    pthread_mutex_unlock(&_mutex);
}

- (void)_deliverHotkey:(NSString *)name
{
    if ([self _isStopping]) return;
    [(NSObject *)_delegate performSelectorOnMainThread:@selector(x11WatcherHotkey:)
        withObject:name waitUntilDone:NO];
}

- (void)_deliverForeground:(NSDictionary *)info
{
    if ([self _isStopping]) return;
    [(NSObject *)_delegate performSelectorOnMainThread:@selector(x11WatcherForegroundChanged:)
        withObject:info waitUntilDone:NO];
}

- (void)_threadMain
{
    Display *display = XOpenDisplay(NULL);
    if (!display) {
        NSLog(@"[WMDiscord] X11 watcher: cannot open display; hotkeys and game detection are off.");
        return;
    }
    WMX11RegisterDisplay(display);
    Window root = DefaultRootWindow(display);
    Atom netActive = XInternAtom(display, "_NET_ACTIVE_WINDOW", False);
    Atom netState = XInternAtom(display, "_NET_WM_STATE", False);
    Atom netFullscreen = XInternAtom(display, "_NET_WM_STATE_FULLSCREEN", False);
    Atom wmState = XInternAtom(display, "WM_STATE", False);

    int rrEvent = 0, rrError = 0, rrMajor = 0, rrMinor = 0;
    BOOL hasRandr15 = XRRQueryExtension(display, &rrEvent, &rrError) &&
        XRRQueryVersion(display, &rrMajor, &rrMinor) && (rrMajor > 1 || (rrMajor == 1 && rrMinor >= 5));

    XSelectInput(display, root, SubstructureNotifyMask | PropertyChangeMask | KeyPressMask);

    /* Hotkeys.  A BadAccess means another client owns the combination. */
    WMGrabbedKey grabbed[8];
    int grabbedCount = 0;
    unsigned int lockVariants[4] = {0, LockMask, Mod2Mask, LockMask | Mod2Mask};
    for (NSArray *entry in _hotkeys) {
        if (grabbedCount >= 8 || [entry count] != 2) continue;
        NSString *name = [entry objectAtIndex:0];
        NSString *spec = [entry objectAtIndex:1];
        unsigned int modifiers = 0;
        KeySym sym = NoSymbol;
        if (!WMParseHotkey(spec, &modifiers, &sym)) {
            if ([spec length]) NSLog(@"[WMDiscord] Ignoring invalid hotkey '%@' for %@.", spec, name);
            continue;
        }
        KeyCode code = XKeysymToKeycode(display, sym);
        if (code == 0) continue;
        WMX11ResetError();
        for (int v = 0; v < 4; v++)
            XGrabKey(display, code, modifiers | lockVariants[v], root, False, GrabModeAsync, GrabModeAsync);
        XSync(display, False);
        if (WMX11TakeError()) {
            NSLog(@"[WMDiscord] Hotkey %@ (%@) is already taken by another program; use the menu or `WMDiscord --%@` instead.",
                spec, name, name);
            for (int v = 0; v < 4; v++) XUngrabKey(display, code, modifiers | lockVariants[v], root);
            XSync(display, False);
            (void)WMX11TakeError();
            continue;
        }
        WMGrabbedKey *key = &grabbed[grabbedCount++];
        strncpy(key->name, [name UTF8String], sizeof(key->name) - 1);
        key->name[sizeof(key->name) - 1] = '\0';
        key->keycode = code;
        key->modifiers = modifiers;
        NSLog(@"[WMDiscord] Hotkey %@ -> %@", spec, name);
    }

    const char **gamePatterns = WMCStringList(_gamePatterns);
    const char **ignorePatterns = WMCStringList(_ignorePatterns);
    WMGameRules rules;
    rules.gamePatterns = gamePatterns;
    rules.ignorePatterns = ignorePatterns;
    rules.fullscreenIsGame = _fullscreenIsGame;

    int fd = ConnectionNumber(display);
    double nextEvaluation = 0.0, lastRaise = 0.0;
    BOOL stackDirty = YES;
    unsigned int relevantMods = ControlMask | Mod1Mask | ShiftMask | Mod4Mask;

    while (![self _isStopping]) {
        struct pollfd pfd;
        pfd.fd = fd; pfd.events = POLLIN; pfd.revents = 0;
        if (!XPending(display)) (void)poll(&pfd, 1, 200);
        BOOL focusDirty = NO;
        while (XPending(display)) {
            XEvent event;
            XNextEvent(display, &event);
            if (event.type == KeyPress) {
                for (int i = 0; i < grabbedCount; i++) {
                    if (event.xkey.keycode == grabbed[i].keycode &&
                        (event.xkey.state & relevantMods) == grabbed[i].modifiers) {
                        NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
                        [self _deliverHotkey:[NSString stringWithUTF8String:grabbed[i].name]];
                        [pool drain];
                    }
                }
            } else if (event.type == PropertyNotify) {
                if (event.xproperty.atom == netActive) focusDirty = YES;
            } else if (event.type == ConfigureNotify || event.type == MapNotify ||
                       event.type == CirculateNotify || event.type == CreateNotify) {
                stackDirty = YES;
                if (event.type != CreateNotify) focusDirty = YES;
            }
        }

        double now = WMNow();
        if (focusDirty || now >= nextEvaluation) {
            NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
            nextEvaluation = now + 0.5;
            Window own[4];
            pthread_mutex_lock(&_mutex);
            memcpy(own, _ownWindows, sizeof(own));
            pthread_mutex_unlock(&_mutex);

            Window focused = None;
            unsigned char *data = NULL;
            unsigned long count = 0;
            if (WMGetWindowProperty(display, root, netActive, XA_WINDOW, &data, &count) && count > 0)
                focused = ((Window *)data)[0];
            if (data) XFree(data);
            if (focused == None) {
                int revert = 0;
                XGetInputFocus(display, &focused, &revert);
                if (focused == PointerRoot) focused = None;
            }

            WMRect monitors[WM_MAX_MONITORS];
            int monitorCount = WMQueryMonitors(display, root, hasRandr15, monitors);
            NSString *verdictName = @"none";
            NSString *className = @"";
            WMRect monitor = monitors[0];
            BOOL isGame = NO;
            if (focused != None && focused != root) {
                Window top = WMTopLevel(display, focused, root);
                Window client = (top != None) ? WMFindClient(display, top, wmState, 0) : None;
                XWindowAttributes topAttributes;
                memset(&topAttributes, 0, sizeof(topAttributes));
                BOOL overrideRedirect = NO;
                if (client == None && top != None && XGetWindowAttributes(display, top, &topAttributes)) {
                    overrideRedirect = topAttributes.override_redirect;
                    client = top;
                }
                BOOL isOwn = NO;
                for (int i = 0; i < 4; i++)
                    if (own[i] != None && (own[i] == client || own[i] == top || own[i] == focused)) isOwn = YES;
                XWindowAttributes attributes;
                if (client != None && !isOwn && XGetWindowAttributes(display, client, &attributes) &&
                    attributes.map_state == IsViewable) {
                    WMForegroundWindow window;
                    memset(&window, 0, sizeof(window));
                    int rx = 0, ry = 0;
                    Window child = None;
                    XTranslateCoordinates(display, client, root, 0, 0, &rx, &ry, &child);
                    window.client.x = rx; window.client.y = ry;
                    window.client.width = attributes.width; window.client.height = attributes.height;
                    window.overrideRedirect = overrideRedirect || attributes.override_redirect;
                    XClassHint hint;
                    memset(&hint, 0, sizeof(hint));
                    if (XGetClassHint(display, client, &hint)) {
                        window.instanceName = hint.res_name;
                        window.className = hint.res_class;
                        className = [NSString stringWithFormat:@"%s/%s",
                            hint.res_name ? hint.res_name : "", hint.res_class ? hint.res_class : ""];
                    }
                    if (WMGetWindowProperty(display, client, netState, XA_ATOM, &data, &count)) {
                        for (unsigned long i = 0; i < count; i++)
                            if (((Atom *)data)[i] == netFullscreen) window.fullscreenState = 1;
                    }
                    if (data) { XFree(data); data = NULL; }
                    WMGameVerdict verdict = WMClassifyForeground(&window, monitors, monitorCount, &rules);
                    isGame = WMGameVerdictIsGame(verdict);
                    verdictName = verdict == WMGameVerdictByClass ? @"class" :
                        (verdict == WMGameVerdictFullscreen ? @"fullscreen" :
                        (verdict == WMGameVerdictIgnored ? @"ignored" : @"none"));
                    int index = WMMonitorForRect(window.client, monitors, monitorCount);
                    if (index >= 0) monitor = monitors[index];
                    if (hint.res_name) XFree(hint.res_name);
                    if (hint.res_class) XFree(hint.res_class);
                } else if (isOwn) {
                    /* Focus moved to our own panel: keep the previous verdict. */
                    verdictName = nil;
                }
            }
            if (verdictName) {
                NSDictionary *info = [NSDictionary dictionaryWithObjectsAndKeys:
                    [NSNumber numberWithBool:isGame], WMForegroundIsGameKey,
                    verdictName, WMForegroundVerdictKey,
                    className, WMForegroundClassKey,
                    [NSArray arrayWithObjects:[NSNumber numberWithInt:monitor.x], [NSNumber numberWithInt:monitor.y],
                        [NSNumber numberWithInt:monitor.width], [NSNumber numberWithInt:monitor.height], nil],
                        WMForegroundMonitorKey, nil];
                if (![info isEqual:_lastForeground]) {
                    [_lastForeground release];
                    _lastForeground = [info retain];
                    [self _deliverForeground:info];
                }
            }
            (void)WMX11TakeError();
            [pool drain];
            stackDirty = YES;
        }

        /* Keep the overlay above everything except unmanaged fullscreen
           windows (screen lockers), at most 20 times per second. */
        pthread_mutex_lock(&_mutex);
        Window keep = _keepOnTop;
        pthread_mutex_unlock(&_mutex);
        if (keep != None && stackDirty && now - lastRaise >= 0.05) {
            stackDirty = NO;
            Window rootReturn = None, parent = None, *children = NULL;
            unsigned int count = 0;
            if (XQueryTree(display, root, &rootReturn, &parent, &children, &count) && count > 0) {
                Window topmost = children[count - 1];
                BOOL keepIsMapped = NO, lockerOnTop = NO;
                for (unsigned int i = 0; i < count; i++) if (children[i] == keep) keepIsMapped = YES;
                if (topmost != keep && keepIsMapped) {
                    /* Is anything above us an unmanaged window covering a monitor? */
                    WMRect monitors[WM_MAX_MONITORS];
                    int monitorCount = WMQueryMonitors(display, root, hasRandr15, monitors);
                    BOOL above = NO;
                    for (unsigned int i = 0; i < count && !lockerOnTop; i++) {
                        if (children[i] == keep) { above = YES; continue; }
                        if (!above) continue;
                        XWindowAttributes attributes;
                        if (XGetWindowAttributes(display, children[i], &attributes) &&
                            attributes.override_redirect && attributes.map_state == IsViewable) {
                            WMRect rect = {attributes.x, attributes.y, attributes.width, attributes.height};
                            int index = WMMonitorForRect(rect, monitors, monitorCount);
                            /* Window managers (Window Maker included) create their
                               own frame windows override-redirect; a frame holds
                               a managed client (WM_STATE), a screen locker does not. */
                            if (index >= 0 && WMRectCoversMonitor(rect, monitors[index]) &&
                                WMFindClient(display, children[i], wmState, 0) == None) lockerOnTop = YES;
                        }
                    }
                    if (!lockerOnTop) {
                        XRaiseWindow(display, keep);
                        XFlush(display);
                        lastRaise = now;
                    }
                }
            }
            if (children) XFree(children);
            (void)WMX11TakeError();
        }
    }

    for (int i = 0; i < grabbedCount; i++)
        for (int v = 0; v < 4; v++)
            XUngrabKey(display, grabbed[i].keycode, grabbed[i].modifiers | lockVariants[v], root);
    WMFreeCStringList(gamePatterns);
    WMFreeCStringList(ignorePatterns);
    XSync(display, False);
    WMX11UnregisterDisplay(display);
    XCloseDisplay(display);
}
@end
