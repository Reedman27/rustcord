// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_PANEL_VIEW_H
#define WM_PANEL_VIEW_H

#import <AppKit/AppKit.h>
#import "WMAvatarCache.h"

/* Content of the desktop panel: a normal, titled Window Maker window (the
   window manager draws the real titlebar, miniaturize and close buttons). */
@interface WMPanelView : NSView
{
    NSArray *_participants;
    NSString *_status;
    NSString *_channel;
    NSString *_footerHint;
    BOOL _selfMuted;
    BOOL _selfDeafened;
    BOOL _clickThrough;
    WMAvatarCache *_avatarCache; /* assign; owned by the app delegate */
}
- (void)setStatus:(NSString *)status channel:(NSString *)channel;
- (void)setParticipants:(NSArray *)participants selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened;
- (void)setAvatarCache:(WMAvatarCache *)cache;
- (void)setClickThrough:(BOOL)value;
- (void)setFooterHint:(NSString *)hint;
/* Content height that shows `rows` participant rows. */
+ (CGFloat)contentHeightForRows:(NSUInteger)rows;
@end

#endif
