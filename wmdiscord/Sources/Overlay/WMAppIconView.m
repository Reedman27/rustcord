// SPDX-License-Identifier: GPL-2.0-only
#import "WMAppIconView.h"
#import "WMDrawing.h"
#import <GNUstepGUI/GSDisplayServer.h>

@implementation WMAppIconView
- (void)setState:(WMIconState)state count:(NSUInteger)count speaking:(BOOL)speaking
       selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened overlayActive:(BOOL)overlayActive
{
    if (state == _state && count == _count && speaking == _speaking && muted == _selfMuted &&
        deafened == _selfDeafened && overlayActive == _overlayActive) return;
    _state = state; _count = count; _speaking = speaking;
    _selfMuted = muted; _selfDeafened = deafened; _overlayActive = overlayActive;
    [self setNeedsDisplay:YES];
}

- (void)drawRect:(NSRect)dirtyRect
{
    (void)dirtyRect;
    NSRect bounds = [self bounds];
    /* The window manager's icon tile, so it matches every other docked app. */
    NSImage *tile = [GSCurrentServer() iconTileImage];
    if (tile) [tile drawInRect:bounds fromRect:NSZeroRect operation:NSCompositeSourceOver fraction:1.0];
    else { [WMColor(0.55, 0.58, 0.62, 1.0) setFill]; NSRectFill(bounds); }

    CGFloat size = MIN(bounds.size.width, bounds.size.height);
    NSRect disc = NSMakeRect(NSMidX(bounds) - size * 0.33, NSMidY(bounds) - size * 0.33, size * 0.66, size * 0.66);
    NSColor *color = _state == WMIconStateInVoice ? WMColor(0.35, 0.40, 0.95, 1.0) :
        (_state == WMIconStateConnected ? WMColor(0.30, 0.34, 0.55, 1.0) :
        (_state == WMIconStateAttention ? WMColor(0.86, 0.55, 0.15, 1.0) : WMColor(0.32, 0.33, 0.36, 1.0)));
    [color setFill];
    [[NSBezierPath bezierPathWithOvalInRect:disc] fill];
    if (_speaking) {
        NSBezierPath *ring = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(disc, -2.0, -2.0)];
        [WMColor(0.26, 0.86, 0.42, 1.0) setStroke];
        [ring setLineWidth:3.0];
        [ring stroke];
    }
    WMDrawHeadset(NSInsetRect(disc, size * 0.12, size * 0.12),
        _state == WMIconStateOffline ? WMColor(0.62, 0.64, 0.67, 1.0) : WMColor(1.0, 1.0, 1.0, 1.0));
    if (_selfMuted || _selfDeafened) {
        NSBezierPath *slash = [NSBezierPath bezierPath];
        [slash moveToPoint:NSMakePoint(NSMinX(disc) + 4.0, NSMinY(disc) + 4.0)];
        [slash lineToPoint:NSMakePoint(NSMaxX(disc) - 4.0, NSMaxY(disc) - 4.0)];
        [WMColor(0.93, 0.26, 0.27, 1.0) setStroke];
        [slash setLineWidth:3.5];
        [slash stroke];
    }
    if (_state == WMIconStateInVoice) {
        NSString *count = [NSString stringWithFormat:@"%lu", (unsigned long)_count];
        NSDictionary *attrs = WMTextAttributes([NSFont boldSystemFontOfSize:10.0], WMColor(1.0, 1.0, 1.0, 1.0));
        NSSize textSize = [count sizeWithAttributes:attrs];
        NSRect badge = NSMakeRect(NSMaxX(bounds) - textSize.width - 12.0, NSMinY(bounds) + 4.0, textSize.width + 8.0, 14.0);
        [WMColor(0.12, 0.13, 0.15, 1.0) setFill];
        NSRectFill(badge);
        [count drawAtPoint:NSMakePoint(NSMinX(badge) + 4.0, NSMinY(badge) + (14.0 - textSize.height) / 2.0)
            withAttributes:attrs];
    }
    if (_overlayActive) {
        /* Small "on screen in game" marker, top left. */
        [WMColor(0.26, 0.86, 0.42, 1.0) setFill];
        NSRectFill(NSMakeRect(NSMinX(bounds) + 5.0, NSMaxY(bounds) - 9.0, 5.0, 5.0));
    }
}
@end
