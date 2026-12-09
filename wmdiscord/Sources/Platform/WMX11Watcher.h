// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_X11_WATCHER_H
#define WM_X11_WATCHER_H

#import <Foundation/Foundation.h>
#include <pthread.h>
#include <X11/Xlib.h>

/* Keys of the foreground dictionary passed to the delegate. */
extern NSString *const WMForegroundIsGameKey;      /* NSNumber BOOL */
extern NSString *const WMForegroundVerdictKey;     /* NSString: none|ignored|class|fullscreen */
extern NSString *const WMForegroundClassKey;       /* NSString WM_CLASS "instance/Class" */
extern NSString *const WMForegroundMonitorKey;     /* NSArray x,y,w,h (X coordinates) */

@protocol WMX11WatcherDelegate <NSObject>
/* Both are delivered on the main thread. */
- (void)x11WatcherHotkey:(NSString *)name;
- (void)x11WatcherForegroundChanged:(NSDictionary *)info;
@end

/* One worker thread with its own Display connection.  It
   - grabs global hotkeys on the root window,
   - follows the focused window (_NET_ACTIVE_WINDOW, falling back to the input
     focus) and classifies it as a game or not,
   - keeps one override-redirect window raised above everything a window
     manager stacks (including fullscreen games), except screen lockers. */
@interface WMX11Watcher : NSObject
{
@private
    id<WMX11WatcherDelegate> _delegate; /* assign */
    NSArray *_hotkeys;       /* NSArray of NSArray [name, spec] */
    NSArray *_gamePatterns;  /* NSString fnmatch patterns */
    NSArray *_ignorePatterns;
    BOOL _fullscreenIsGame;
    pthread_t _thread;
    pthread_mutex_t _mutex;
    BOOL _started;
    BOOL _stopping;
    Window _keepOnTop;
    Window _ownWindows[4];
    NSDictionary *_lastForeground;
}
- (id)initWithDelegate:(id<WMX11WatcherDelegate>)delegate
               hotkeys:(NSArray *)hotkeys
          gamePatterns:(NSArray *)gamePatterns
        ignorePatterns:(NSArray *)ignorePatterns
      fullscreenIsGame:(BOOL)fullscreenIsGame;
- (BOOL)start;
- (void)stop;
/* None stops raising.  Thread-safe. */
- (void)setKeepOnTopWindow:(Window)window;
/* Windows of this process, never classified as the foreground game. */
- (void)setOwnWindows:(const Window *)windows count:(int)count;
@end

/* "ctrl+alt+o" -> modifier mask and keysym. Returns NO for an invalid spec. */
BOOL WMParseHotkey(NSString *spec, unsigned int *modifiers, KeySym *keysym);

#endif
