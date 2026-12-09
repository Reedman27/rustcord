// SPDX-License-Identifier: GPL-2.0-only
#import <AppKit/AppKit.h>
#import "App/WMAppDelegate.h"
#include <locale.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <signal.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>

#define WM_VERSION "0.4.0"

NSString *WMPIDFilePath = nil;

static void WMUsage(FILE *out)
{
    fprintf(out,
        "WMDiscord " WM_VERSION " - Discord voice overlay for Window Maker and X11\n\n"
        "Usage: WMDiscord [options]\n\n"
        "  --demo                    simulated voice channel (no Discord needed)\n"
        "  --overlay=auto|always|never\n"
        "                            game overlay: over detected games (default), always, off\n"
        "  --corner=top-left|top-right|bottom-left|bottom-right\n"
        "  --only-speaking           game overlay lists only people who are talking\n"
        "  --hide-panel              start without the panel window\n"
        "  --hide-until-voice        show the panel only while you are in a voice channel\n"
        "  --auth=streamkit|app      sign-in method (default streamkit, see docs/DISCORD-RPC.md)\n"
        "  --transport=auto|ipc|ws   how to reach the Discord client\n"
        "  --sign-out                forget the saved Discord authorization first\n"
        "  --reset                   reset click-through, panel visibility and position\n\n"
        "Control a running WMDiscord (for Window Maker menus and key bindings):\n"
        "  --toggle-overlay          hide/show the game overlay      (signal USR1)\n"
        "  --toggle-panel            hide/show the panel              (signal USR2)\n"
        "  --reconnect               reconnect to Discord             (signal HUP)\n"
        "  --quit                    quit                             (signal TERM)\n\n"
        "  --help, --version\n\n"
        "Hotkeys: Ctrl+Alt+I overlay, Ctrl+Alt+O panel click-through, Ctrl+Alt+P panel.\n"
        "Preferences: `defaults write WMDiscord <key> <value>` (keys in docs/OVERLAY.md).\n");
}

static NSString *WMRuntimePIDPath(void)
{
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    if (runtime && runtime[0])
        return [[NSString stringWithUTF8String:runtime] stringByAppendingPathComponent:@"wmdiscord.pid"];
    return [NSString stringWithFormat:@"/tmp/wmdiscord-%lu.pid", (unsigned long)getuid()];
}

/* PID of a running WMDiscord owned by us, or 0. */
static pid_t WMRunningInstance(NSString *path)
{
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    pid_t pid = (pid_t)[text intValue];
    if (pid <= 1 || pid == getpid()) return 0;
    if (kill(pid, 0) != 0 && errno == ESRCH) return 0;
    NSString *comm = [NSString stringWithContentsOfFile:[NSString stringWithFormat:@"/proc/%d/comm", (int)pid]
        encoding:NSUTF8StringEncoding error:NULL];
    if (comm && ![[comm stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]]
            hasPrefix:@"WMDiscord"]) return 0; /* stale file, PID reused */
    return pid;
}

int main(int argc, const char **argv)
{
    /* Discord RPC JSON is UTF-8; GNUstep's legacy default is ISO-8859-1. */
    (void)setenv("GNUSTEP_STRING_ENCODING", "NSUTF8StringEncoding", 1);
    (void)setlocale(LC_CTYPE, "");

    NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
    NSMutableDictionary *options = [NSMutableDictionary dictionary];
    for (int i = 1; i < argc; i++) {
        const char *arg = argv[i];
        if (strncmp(arg, "--", 2) != 0) continue; /* GNUstep's own -Key value arguments */
        NSString *text = [NSString stringWithUTF8String:arg + 2];
        NSRange equals = [text rangeOfString:@"="];
        if (equals.location != NSNotFound)
            [options setObject:[text substringFromIndex:NSMaxRange(equals)] forKey:[text substringToIndex:equals.location]];
        else
            [options setObject:@"" forKey:text];
    }
    if ([options objectForKey:@"help"] || [options objectForKey:@"h"]) { WMUsage(stdout); [pool drain]; return 0; }
    if ([options objectForKey:@"version"]) { puts("WMDiscord " WM_VERSION); [pool drain]; return 0; }

    NSString *pidPath = WMRuntimePIDPath();
    pid_t running = WMRunningInstance(pidPath);
    NSArray *controls = [NSArray arrayWithObjects:@"toggle-overlay", @"toggle-panel", @"reconnect", @"quit", nil];
    int signals[] = {SIGUSR1, SIGUSR2, SIGHUP, SIGTERM};
    for (NSUInteger i = 0; i < [controls count]; i++) {
        if (![options objectForKey:[controls objectAtIndex:i]]) continue;
        if (!running) { fprintf(stderr, "WMDiscord is not running.\n"); [pool drain]; return 1; }
        kill(running, signals[i]);
        [pool drain];
        return 0;
    }
    if (running && [options objectForKey:@"hide-panel"]) {
        /* A background start (autostart, or Rustcord starting its overlay) while one is
           already running: nothing to do, it finds the new voice source by itself. */
        fprintf(stderr, "WMDiscord is already running (pid %d).\n", (int)running);
        [pool drain];
        return 0;
    }
    if (running) {
        /* Launching again (e.g. from the dock) brings the panel back. */
        fprintf(stderr, "WMDiscord is already running (pid %d); toggling its panel.\n", (int)running);
        kill(running, SIGUSR2);
        [pool drain];
        return 0;
    }
    NSString *pidText = [NSString stringWithFormat:@"%d\n", (int)getpid()];
    int fd = open([pidPath fileSystemRepresentation], O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd >= 0) {
        if (write(fd, [pidText UTF8String], strlen([pidText UTF8String])) < 0)
            fprintf(stderr, "WMDiscord: could not write %s\n", [pidPath fileSystemRepresentation]);
        close(fd);
        WMPIDFilePath = [pidPath copy];
    }
    WMCommandLineOptions = [options copy];

    [NSApplication sharedApplication];
    WMAppDelegate *delegate = [[WMAppDelegate alloc] init];
    [NSApp setDelegate:delegate];
    [NSApp run];
    [delegate release];
    [pool drain];
    return 0;
}
