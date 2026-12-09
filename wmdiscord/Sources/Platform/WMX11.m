// SPDX-License-Identifier: GPL-2.0-only
#import "WMX11.h"
#import <GNUstepGUI/GSDisplayServer.h>
#include <X11/Xatom.h>
#include <X11/extensions/shape.h>
#include <pthread.h>
#include <string.h>

#define WM_MAX_OWN_DISPLAYS 8

static pthread_mutex_t gDisplayMutex = PTHREAD_MUTEX_INITIALIZER;
static Display *gOwnDisplays[WM_MAX_OWN_DISPLAYS];
static XErrorHandler gPreviousHandler = NULL;
static pthread_once_t gHandlerOnce = PTHREAD_ONCE_INIT;
/* Errors arrive in the thread that called XSync on that connection. */
static __thread int gLastErrorCode = 0;

void WMX11ResetError(void) { gLastErrorCode = 0; }
int WMX11TakeError(void) { int code = gLastErrorCode; gLastErrorCode = 0; return code; }

static int WMX11ErrorHandler(Display *display, XErrorEvent *event)
{
    BOOL ours = NO;
    pthread_mutex_lock(&gDisplayMutex);
    for (int i = 0; i < WM_MAX_OWN_DISPLAYS; i++)
        if (gOwnDisplays[i] == display) { ours = YES; break; }
    pthread_mutex_unlock(&gDisplayMutex);
    if (ours) {
        gLastErrorCode = event ? event->error_code : 1;
        /* Windows we inspect belong to other clients and can disappear at any
           moment (a game quitting).  Xlib's default handler would exit(). */
        return 0;
    }
    return gPreviousHandler ? gPreviousHandler(display, event) : 0;
}

static void WMX11DoInstallHandler(void)
{
    gPreviousHandler = XSetErrorHandler(WMX11ErrorHandler);
}

void WMX11InstallErrorHandler(void)
{
    (void)pthread_once(&gHandlerOnce, WMX11DoInstallHandler);
}

void WMX11RegisterDisplay(Display *display)
{
    if (!display) return;
    WMX11InstallErrorHandler();
    pthread_mutex_lock(&gDisplayMutex);
    for (int i = 0; i < WM_MAX_OWN_DISPLAYS; i++)
        if (!gOwnDisplays[i]) { gOwnDisplays[i] = display; break; }
    pthread_mutex_unlock(&gDisplayMutex);
}

void WMX11UnregisterDisplay(Display *display)
{
    pthread_mutex_lock(&gDisplayMutex);
    for (int i = 0; i < WM_MAX_OWN_DISPLAYS; i++)
        if (gOwnDisplays[i] == display) gOwnDisplays[i] = NULL;
    pthread_mutex_unlock(&gDisplayMutex);
}

Display *WMX11MainDisplay(void)
{
    static Display *display = NULL;
    static BOOL tried = NO;
    if (!tried) {
        tried = YES;
        display = XOpenDisplay(NULL);
        if (display) WMX11RegisterDisplay(display);
        else NSLog(@"[WMDiscord] Could not open an X11 display connection; X11 features are off.");
    }
    return display;
}

Window WMX11WindowForNSWindow(NSWindow *window)
{
    if (!window) return None;
    GSDisplayServer *server = GSCurrentServer();
    if (!server || ![server respondsToSelector:@selector(windowDevice:)]) return None;
    /* gnustep-back's X11 server returns the window's XID here. */
    void *device = [server windowDevice:(int)[window windowNumber]];
    return (Window)(uintptr_t)device;
}

BOOL WMX11MakeOverrideRedirect(NSWindow *window)
{
    Display *display = WMX11MainDisplay();
    Window xid = WMX11WindowForNSWindow(window);
    if (!display || xid == None) return NO;
    XSetWindowAttributes attributes;
    memset(&attributes, 0, sizeof(attributes));
    attributes.override_redirect = True;
    XChangeWindowAttributes(display, xid, CWOverrideRedirect, &attributes);

    /* Hint for compositors and tools: a notification-like, non-focusable window. */
    Atom type = XInternAtom(display, "_NET_WM_WINDOW_TYPE", False);
    Atom notification = XInternAtom(display, "_NET_WM_WINDOW_TYPE_NOTIFICATION", False);
    XChangeProperty(display, xid, type, XA_ATOM, 32, PropModeReplace, (unsigned char *)&notification, 1);
    /* Keep the compositor compositing (do not unredirect) while we are shown. */
    Atom bypass = XInternAtom(display, "_NET_WM_BYPASS_COMPOSITOR", False);
    unsigned long two = 2;
    XChangeProperty(display, xid, bypass, XA_CARDINAL, 32, PropModeReplace, (unsigned char *)&two, 1);
    XWMHints *hints = XAllocWMHints();
    if (hints) {
        hints->flags = InputHint;
        hints->input = False;
        XSetWMHints(display, xid, hints);
        XFree(hints);
    }
    XSync(display, False);
    return YES;
}

void WMX11SetPanelType(NSWindow *window)
{
    Display *display = WMX11MainDisplay();
    Window xid = WMX11WindowForNSWindow(window);
    if (!display || xid == None) return;
    Atom type = XInternAtom(display, "_NET_WM_WINDOW_TYPE", False);
    Atom utility = XInternAtom(display, "_NET_WM_WINDOW_TYPE_UTILITY", False);
    XChangeProperty(display, xid, type, XA_ATOM, 32, PropModeReplace, (unsigned char *)&utility, 1);
    XFlush(display);
}

static void WMX11RequestState(Display *display, Window xid, BOOL add, Atom first, Atom second)
{
    XEvent event;
    memset(&event, 0, sizeof(event));
    event.xclient.type = ClientMessage;
    event.xclient.window = xid;
    event.xclient.message_type = XInternAtom(display, "_NET_WM_STATE", False);
    event.xclient.format = 32;
    event.xclient.data.l[0] = add ? 1 : 0; /* _NET_WM_STATE_ADD / _REMOVE */
    event.xclient.data.l[1] = (long)first;
    event.xclient.data.l[2] = (long)second;
    event.xclient.data.l[3] = 1; /* source: normal application */
    XSendEvent(display, DefaultRootWindow(display), False,
        SubstructureRedirectMask | SubstructureNotifyMask, &event);
}

void WMX11SetPanelState(NSWindow *window, BOOL above, BOOL sticky)
{
    Display *display = WMX11MainDisplay();
    Window xid = WMX11WindowForNSWindow(window);
    if (!display || xid == None) return;
    WMX11RequestState(display, xid, above, XInternAtom(display, "_NET_WM_STATE_ABOVE", False), None);
    WMX11RequestState(display, xid, sticky, XInternAtom(display, "_NET_WM_STATE_STICKY", False), None);
    WMX11RequestState(display, xid, YES, XInternAtom(display, "_NET_WM_STATE_SKIP_TASKBAR", False),
        XInternAtom(display, "_NET_WM_STATE_SKIP_PAGER", False));
    XFlush(display);
}

BOOL WMX11HasShapeExtension(void)
{
    static int cached = -1;
    if (cached < 0) {
        Display *display = WMX11MainDisplay();
        int eventBase = 0, errorBase = 0, major = 0, minor = 0;
        cached = (display && XShapeQueryExtension(display, &eventBase, &errorBase) &&
            XShapeQueryVersion(display, &major, &minor) && (major > 1 || (major == 1 && minor >= 1))) ? 1 : 0;
    }
    return cached == 1;
}

BOOL WMX11SetInputPassThrough(NSWindow *window, BOOL passThrough)
{
    Display *display = WMX11MainDisplay();
    Window xid = WMX11WindowForNSWindow(window);
    if (!display || xid == None || !WMX11HasShapeExtension()) return NO;
    if (passThrough)
        XShapeCombineRectangles(display, xid, ShapeInput, 0, 0, NULL, 0, ShapeSet, Unsorted);
    else
        XShapeCombineMask(display, xid, ShapeInput, 0, 0, None, ShapeSet);
    XFlush(display);
    return YES;
}

BOOL WMX11SetBoundingShape(NSWindow *window, const WMX11ShapePart *parts, int count)
{
    Display *display = WMX11MainDisplay();
    Window xid = WMX11WindowForNSWindow(window);
    if (!display || xid == None || !WMX11HasShapeExtension()) return NO;
    if (count <= 0 || !parts) {
        XShapeCombineMask(display, xid, ShapeBounding, 0, 0, None, ShapeSet);
        XFlush(display);
        return YES;
    }
    NSRect frame = [window frame];
    unsigned int width = (unsigned int)MAX(1.0, frame.size.width);
    unsigned int height = (unsigned int)MAX(1.0, frame.size.height);
    Pixmap mask = XCreatePixmap(display, xid, width, height, 1);
    GC gc = XCreateGC(display, mask, 0, NULL);
    XSetForeground(display, gc, 0);
    XFillRectangle(display, mask, gc, 0, 0, width, height);
    XSetForeground(display, gc, 1);
    for (int i = 0; i < count; i++) {
        if (parts[i].ellipse)
            XFillArc(display, mask, gc, parts[i].x, parts[i].y, parts[i].width, parts[i].height, 0, 360 * 64);
        else
            XFillRectangle(display, mask, gc, parts[i].x, parts[i].y, parts[i].width, parts[i].height);
    }
    XShapeCombineMask(display, xid, ShapeBounding, 0, 0, mask, ShapeSet);
    XFreeGC(display, gc);
    XFreePixmap(display, mask);
    XFlush(display);
    return YES;
}
