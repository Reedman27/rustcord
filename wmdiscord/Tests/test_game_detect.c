// SPDX-License-Identifier: GPL-2.0-only
#include "../Sources/Platform/WMGameDetect.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;
#define CHECK(cond, msg) do { if (!(cond)) { fprintf(stderr, "FAIL: %s\n", msg); failures++; } } while (0)

static WMForegroundWindow W(const char *name, int fullscreen, int x, int y, int w, int h)
{
    WMForegroundWindow win;
    memset(&win, 0, sizeof(win));
    win.instanceName = name; win.className = name;
    win.fullscreenState = fullscreen;
    win.client.x = x; win.client.y = y; win.client.width = w; win.client.height = h;
    return win;
}

int main(void)
{
    WMRect monitors[2] = {{0, 0, 1920, 1080}, {1920, 0, 2560, 1440}};
    WMGameRules rules = {NULL, NULL, 1};
    WMForegroundWindow win;

    win = W("steam_app_570", 0, 100, 100, 800, 600);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictByClass, "Steam games match by class even windowed");
    win = W("Overwatch.exe", 0, 0, 0, 640, 480);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictByClass, "Wine windows match *.exe (case-insensitive)");
    win = W("some_native_game", 1, 0, 0, 1920, 1080);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictFullscreen, "fullscreen state means game");
    win = W("borderless", 0, 1920, 0, 2560, 1440);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictFullscreen, "borderless window covering monitor 2 is a game");
    CHECK(WMMonitorForRect(win.client, monitors, 2) == 1, "monitor of a window on the second screen");
    win = W("xterm", 0, 0, 20, 1920, 1060);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictNone, "a maximized window below a titlebar is not fullscreen");
    win = W("mpv", 1, 0, 0, 1920, 1080);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictIgnored, "fullscreen video players are ignored");
    win = W("Navigator", 1, 0, 0, 1920, 1080);
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictIgnored, "fullscreen browsers are ignored");
    win = W("i3lock", 0, 0, 0, 1920, 1080);
    win.overrideRedirect = 1;
    CHECK(!WMGameVerdictIsGame(WMClassifyForeground(&win, monitors, 2, &rules)), "screen lockers are never games");
    win = W("unknown_or", 0, 0, 0, 1920, 1080);
    win.overrideRedirect = 1;
    CHECK(WMClassifyForeground(&win, monitors, 2, &rules) == WMGameVerdictNone, "unmanaged fullscreen windows are not games");

    const char *const userGames[] = {"Navigator", NULL};
    const char *const userIgnore[] = {"steam_app_*", NULL};
    WMGameRules custom = {userGames, userIgnore, 0};
    win = W("Navigator", 0, 0, 0, 800, 600);
    CHECK(WMClassifyForeground(&win, monitors, 2, &custom) == WMGameVerdictByClass, "user game patterns override built-in ignores");
    win = W("steam_app_570", 1, 0, 0, 1920, 1080);
    CHECK(WMClassifyForeground(&win, monitors, 2, &custom) == WMGameVerdictIgnored, "user ignore patterns beat built-in games");
    win = W("some_native_game", 1, 0, 0, 1920, 1080);
    CHECK(WMClassifyForeground(&win, monitors, 2, &custom) == WMGameVerdictNone, "fullscreen detection can be turned off");

    if (failures) return 1;
    puts("PASS: game detection");
    return 0;
}
