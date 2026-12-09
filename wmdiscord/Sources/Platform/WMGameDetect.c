// SPDX-License-Identifier: GPL-2.0-only
#define _GNU_SOURCE
#include "WMGameDetect.h"
#include <fnmatch.h>
#include <stddef.h>

#ifndef FNM_CASEFOLD
#define FNM_CASEFOLD 0
#endif

const char *const WMDefaultGamePatterns[] = {
    "steam_app_*",      /* every Steam game run through Steam's runtime / Proton */
    "*.exe",            /* Wine / Proton / Lutris windows */
    "gamescope",
    "steam_proton",
    "minecraft*",
    "retroarch",
    NULL
};

const char *const WMDefaultIgnorePatterns[] = {
    /* Fullscreen windows that are not games. */
    "wmdiscord", "gnustep",
    "firefox*", "navigator", "librewolf", "chromium*", "google-chrome*", "brave-browser*",
    "mpv", "vlc", "totem", "celluloid", "smplayer", "mplayer", "haruna", "io.github.celluloid*",
    "xscreensaver*", "i3lock", "xsecurelock", "slock", "xlock",
    "obs", "rustcord*", "discord", "vesktop", "steamwebhelper", "steam",
    "libreoffice*", "soffice", "evince", "zathura", "feh", "sxiv", "nsxiv", "eog",
    NULL
};

static int WMMatchList(const char *const *patterns, const char *name)
{
    if (!patterns || !name || !name[0]) return 0;
    for (size_t i = 0; patterns[i]; i++)
        if (fnmatch(patterns[i], name, FNM_CASEFOLD) == 0) return 1;
    return 0;
}

static int WMMatchAny(const WMForegroundWindow *w, const char *const *patterns)
{
    return WMMatchList(patterns, w->instanceName) || WMMatchList(patterns, w->className);
}

int WMRectCoversMonitor(WMRect client, WMRect monitor)
{
    if (monitor.width <= 0 || monitor.height <= 0) return 0;
    return client.x <= monitor.x && client.y <= monitor.y &&
        client.x + client.width >= monitor.x + monitor.width &&
        client.y + client.height >= monitor.y + monitor.height;
}

int WMMonitorForRect(WMRect client, const WMRect *monitors, int monitorCount)
{
    int best = -1;
    long bestArea = 0;
    for (int i = 0; i < monitorCount; i++) {
        WMRect m = monitors[i];
        int left = client.x > m.x ? client.x : m.x;
        int top = client.y > m.y ? client.y : m.y;
        int right = (client.x + client.width) < (m.x + m.width) ? (client.x + client.width) : (m.x + m.width);
        int bottom = (client.y + client.height) < (m.y + m.height) ? (client.y + client.height) : (m.y + m.height);
        long area = (right > left && bottom > top) ? (long)(right - left) * (long)(bottom - top) : 0;
        if (area > bestArea) { bestArea = area; best = i; }
    }
    return best;
}

WMGameVerdict WMClassifyForeground(const WMForegroundWindow *window,
    const WMRect *monitors, int monitorCount, const WMGameRules *rules)
{
    if (!window) return WMGameVerdictNone;
    const char *const *extraGames = rules ? rules->gamePatterns : NULL;
    const char *const *extraIgnore = rules ? rules->ignorePatterns : NULL;
    int fullscreenIsGame = rules ? rules->fullscreenIsGame : 1;

    /* User game patterns win over everything, so a user can opt a "browser
       game" or emulator back in. */
    if (WMMatchAny(window, extraGames)) return WMGameVerdictByClass;
    if (WMMatchAny(window, extraIgnore) || WMMatchAny(window, WMDefaultIgnorePatterns))
        return WMGameVerdictIgnored;
    /* Unmanaged fullscreen windows are usually screen lockers or splash
       screens; never draw voice names over those. */
    if (window->overrideRedirect) return WMGameVerdictNone;
    if (WMMatchAny(window, WMDefaultGamePatterns)) return WMGameVerdictByClass;
    if (!fullscreenIsGame) return WMGameVerdictNone;
    if (window->fullscreenState) return WMGameVerdictFullscreen;
    int index = WMMonitorForRect(window->client, monitors, monitorCount);
    if (index >= 0 && WMRectCoversMonitor(window->client, monitors[index]))
        return WMGameVerdictFullscreen;
    return WMGameVerdictNone;
}
