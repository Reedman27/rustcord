// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_GAME_DETECT_H
#define WM_GAME_DETECT_H

/* Pure decision logic for "is the focused window a game?".  No Xlib here, so
   it is unit-tested without an X server (Tests/test_game_detect.c). */

typedef struct { int x, y, width, height; } WMRect;

typedef struct {
    const char *instanceName;  /* WM_CLASS res_name, may be NULL */
    const char *className;     /* WM_CLASS res_class, may be NULL */
    int fullscreenState;       /* _NET_WM_STATE_FULLSCREEN present */
    int overrideRedirect;      /* unmanaged window */
    WMRect client;             /* client window in root coordinates */
} WMForegroundWindow;

typedef struct {
    const char *const *gamePatterns;   /* extra fnmatch patterns, NULL-terminated or NULL */
    const char *const *ignorePatterns; /* extra patterns never treated as games */
    int fullscreenIsGame;              /* treat any fullscreen/monitor-covering window as a game */
} WMGameRules;

typedef enum {
    WMGameVerdictNone = 0,
    WMGameVerdictIgnored,     /* matched an ignore pattern (video player, browser, locker...) */
    WMGameVerdictByClass,     /* matched a game pattern (steam_app_*, *.exe, ...) */
    WMGameVerdictFullscreen   /* fullscreen or covers a whole monitor */
} WMGameVerdict;

/* Returns non-zero when the client covers the whole monitor. */
int WMRectCoversMonitor(WMRect client, WMRect monitor);

/* Index of the monitor with the largest overlap, or -1. */
int WMMonitorForRect(WMRect client, const WMRect *monitors, int monitorCount);

WMGameVerdict WMClassifyForeground(const WMForegroundWindow *window,
    const WMRect *monitors, int monitorCount, const WMGameRules *rules);

static inline int WMGameVerdictIsGame(WMGameVerdict verdict)
{
    return verdict == WMGameVerdictByClass || verdict == WMGameVerdictFullscreen;
}

/* Built-in pattern lists (NULL-terminated), exposed for --help and tests. */
extern const char *const WMDefaultGamePatterns[];
extern const char *const WMDefaultIgnorePatterns[];

#endif
