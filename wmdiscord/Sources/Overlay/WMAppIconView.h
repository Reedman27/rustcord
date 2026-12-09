// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_APP_ICON_VIEW_H
#define WM_APP_ICON_VIEW_H

#import <AppKit/AppKit.h>

typedef enum {
    WMIconStateOffline = 0, /* Discord not found */
    WMIconStateConnected,   /* signed in, not in voice */
    WMIconStateInVoice,
    WMIconStateAttention    /* needs the user: approval prompt or declined */
} WMIconState;

/* Live content of the Window Maker application icon (dock it to keep it):
   a headset coloured by connection state, the number of people in voice, a
   green ring while someone talks and a red bar when you are muted. */
@interface WMAppIconView : NSView
{
    WMIconState _state;
    NSUInteger _count;
    BOOL _speaking;
    BOOL _selfMuted;
    BOOL _selfDeafened;
    BOOL _overlayActive;
}
- (void)setState:(WMIconState)state count:(NSUInteger)count speaking:(BOOL)speaking
       selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened overlayActive:(BOOL)overlayActive;
@end

#endif
