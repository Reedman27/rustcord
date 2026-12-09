// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_GAME_OVERLAY_VIEW_H
#define WM_GAME_OVERLAY_VIEW_H

#import <AppKit/AppKit.h>
#import "WMAvatarCache.h"
#import "../Platform/WMX11.h"

/* The in-game overlay: a vertical list of avatar + name pills, like Discord's
   own overlay.  The window is shaped to the pills, so everything between them
   is truly see-through even without a compositor, and it never takes input. */
@interface WMGameOverlayView : NSView
{
    NSArray *_rows;            /* participant snapshots that are shown */
    NSArray *_widths;          /* NSNumber row widths, parallel to _rows */
    NSString *_banner;         /* optional first pill: MUTED / DEAFENED */
    CGFloat _bannerWidth;
    NSUInteger _hiddenCount;   /* "+N" when more people than rows */
    BOOL _alignRight;
    WMAvatarCache *_avatarCache; /* assign */
}
- (void)setAvatarCache:(WMAvatarCache *)cache;
/* Returns YES when what is drawn changed. */
- (BOOL)setParticipants:(NSArray *)participants onlySpeaking:(BOOL)onlySpeaking maxRows:(NSUInteger)maxRows
              selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened;
- (void)setAlignRight:(BOOL)alignRight;
- (NSSize)preferredSize;
- (BOOL)hasContent;
/* Shape parts in window coordinates (origin top-left).  Returns the count. */
- (int)shapeParts:(WMX11ShapePart *)parts max:(int)max;
@end

#endif
