// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_X11_H
#define WM_X11_H

#import <AppKit/AppKit.h>
#include <X11/Xlib.h>

/* Narrow Xlib helpers used from the AppKit main thread. They talk to the X
   server over WMDiscord's own Display connection (never GNUstep's), and the
   window they act on is resolved from GNUstep's real XID, not by title. */

/* The X window that backs an NSWindow, or None. */
Window WMX11WindowForNSWindow(NSWindow *window);

/* A process-wide error handler that swallows errors raised on WMDiscord's own
   Display connections (e.g. BadWindow after a game exits) and forwards every
   other error to the handler that was installed before it (GNUstep's). */
void WMX11InstallErrorHandler(void);
void WMX11RegisterDisplay(Display *display);
void WMX11UnregisterDisplay(Display *display);
/* Error code of the last swallowed error in this thread (after XSync), 0 if none. */
void WMX11ResetError(void);
int WMX11TakeError(void);

/* Main-thread Display connection, opened once. */
Display *WMX11MainDisplay(void);

/* Must be called before the window is mapped for the first time. */
BOOL WMX11MakeOverrideRedirect(NSWindow *window);

/* EWMH for the managed panel: utility type (before first map), then
   above/sticky/skip-taskbar/skip-pager once mapped. */
void WMX11SetPanelType(NSWindow *window);
void WMX11SetPanelState(NSWindow *window, BOOL above, BOOL sticky);

/* X Shape input region: empty (pointer passes through) or default. */
BOOL WMX11SetInputPassThrough(NSWindow *window, BOOL passThrough);

/* X Shape bounding region from rectangles and ellipses, in X coordinates
   (origin top-left of the window).  Pass 0 shapes to reset. */
typedef struct {
    short x, y;
    unsigned short width, height;
    int ellipse; /* 0 = rectangle, 1 = ellipse inscribed in the rectangle */
} WMX11ShapePart;
BOOL WMX11SetBoundingShape(NSWindow *window, const WMX11ShapePart *parts, int count);

BOOL WMX11HasShapeExtension(void);

#endif
