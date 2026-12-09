// SPDX-License-Identifier: GPL-2.0-only
/* A stand-in "game" for the end-to-end test: a window with a Steam-style
   WM_CLASS that asks for _NET_WM_STATE_FULLSCREEN, paints a solid colour,
   raises itself every second (like games that fight for the top), and prints
   every click it receives so the test can prove pointer pass-through.
   Modes: fakegame CLASS [windowed|locker] (locker = unmanaged, like i3lock). */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/Xatom.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv)
{
    const char *klass = argc > 1 ? argv[1] : "steam_app_440";
    int fullscreen = !(argc > 2 && strcmp(argv[2], "windowed") == 0);
    int locker = argc > 2 && strcmp(argv[2], "locker") == 0; /* unmanaged, like i3lock */
    Display *d = XOpenDisplay(NULL);
    if (!d) { fprintf(stderr, "no display\n"); return 1; }
    int s = DefaultScreen(d);
    unsigned w = DisplayWidth(d, s), h = DisplayHeight(d, s);
    if (!fullscreen) { w = 640; h = 400; }
    Window win = XCreateSimpleWindow(d, RootWindow(d, s), 0, 0, w, h, 0, 0, 0x8a1c1c);
    if (locker) {
        XSetWindowAttributes a;
        a.override_redirect = True;
        XChangeWindowAttributes(d, win, CWOverrideRedirect, &a);
    }
    XClassHint hint = {(char *)klass, (char *)klass};
    XSetClassHint(d, win, &hint);
    XStoreName(d, win, "Fake Game");
    if (fullscreen && !locker) {
        Atom state = XInternAtom(d, "_NET_WM_STATE", False);
        Atom fs = XInternAtom(d, "_NET_WM_STATE_FULLSCREEN", False);
        XChangeProperty(d, win, state, XA_ATOM, 32, PropModeReplace, (unsigned char *)&fs, 1);
    }
    XSelectInput(d, win, ButtonPressMask | ExposureMask | StructureNotifyMask);
    XMapRaised(d, win);
    XFlush(d);
    printf("READY 0x%lx\n", (unsigned long)win);
    fflush(stdout);
    for (;;) {
        struct pollfd p = {ConnectionNumber(d), POLLIN, 0};
        if (!XPending(d) && poll(&p, 1, 1000) == 0) {
            XRaiseWindow(d, win); /* games love doing this */
            XSetInputFocus(d, win, RevertToParent, CurrentTime);
            XFlush(d);
            continue;
        }
        while (XPending(d)) {
            XEvent e;
            XNextEvent(d, &e);
            if (e.type == ButtonPress) {
                printf("CLICK %d %d\n", e.xbutton.x_root, e.xbutton.y_root);
                fflush(stdout);
            }
        }
    }
}
