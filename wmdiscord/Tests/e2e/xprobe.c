// SPDX-License-Identifier: GPL-2.0-only
/* Small X inspection tool for the end-to-end test.
     xprobe top                 XID of the topmost mapped child of the root
     xprobe find <title>        XID of the first window titled <title> (WM_NAME or _NET_WM_NAME)
     xprobe mapped <xid>        exit 0 if the window is viewable
     xprobe input-empty <xid>   exit 0 if the window's X Shape input region is empty
     xprobe override <xid>      exit 0 if the window is override-redirect */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/Xatom.h>
#include <X11/extensions/shape.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int title_is(Display *d, Window w, const char *title)
{
    /* GNUstep sets the title as UTF-8 (_NET_WM_NAME / UTF8_STRING WM_NAME). */
    Atom names[2] = {XInternAtom(d, "_NET_WM_NAME", False), XA_WM_NAME};
    for (int i = 0; i < 2; i++) {
        Atom type; int format; unsigned long n, after; unsigned char *v = NULL;
        if (XGetWindowProperty(d, w, names[i], 0, 256, False, AnyPropertyType, &type, &format, &n, &after, &v) == Success && v) {
            int match = format == 8 && strlen(title) == n && memcmp(v, title, n) == 0;
            XFree(v);
            if (match) return 1;
        }
    }
    return 0;
}

static Window find(Display *d, Window w, const char *title, int depth)
{
    if (title_is(d, w, title)) return w;
    if (depth > 3) return None;
    Window r, p, *c = NULL; unsigned n = 0;
    if (!XQueryTree(d, w, &r, &p, &c, &n)) return None;
    Window found = None;
    for (unsigned i = 0; i < n && !found; i++) found = find(d, c[i], title, depth + 1);
    if (c) XFree(c);
    return found;
}

int main(int argc, char **argv)
{
    Display *d = XOpenDisplay(NULL);
    if (!d || argc < 2) return 2;
    Window root = DefaultRootWindow(d);
    if (!strcmp(argv[1], "top")) {
        Window r, p, *c = NULL; unsigned n = 0;
        XQueryTree(d, root, &r, &p, &c, &n);
        for (unsigned i = n; i > 0; i--) {
            XWindowAttributes a;
            if (XGetWindowAttributes(d, c[i - 1], &a) && a.map_state == IsViewable && a.width > 16) {
                printf("0x%lx\n", (unsigned long)c[i - 1]);
                return 0;
            }
        }
        return 1;
    }
    if (!strcmp(argv[1], "find") && argc > 2) {
        Window w = find(d, root, argv[2], 0);
        if (!w) return 1;
        printf("0x%lx\n", (unsigned long)w);
        return 0;
    }
    if (argc < 3) return 2;
    Window w = (Window)strtoul(argv[2], NULL, 0);
    if (!strcmp(argv[1], "mapped")) {
        XWindowAttributes a;
        return XGetWindowAttributes(d, w, &a) && a.map_state == IsViewable ? 0 : 1;
    }
    if (!strcmp(argv[1], "override")) {
        XWindowAttributes a;
        return XGetWindowAttributes(d, w, &a) && a.override_redirect ? 0 : 1;
    }
    if (!strcmp(argv[1], "input-empty")) {
        int count = 0, ordering = 0;
        XRectangle *rects = XShapeGetRectangles(d, w, ShapeInput, &count, &ordering);
        if (rects) XFree(rects);
        printf("%d input rectangles\n", count);
        return count == 0 ? 0 : 1;
    }
    return 2;
}
