// SPDX-License-Identifier: GPL-2.0-only
#import "WMPanelView.h"
#import "WMDrawing.h"

#define WM_PANEL_HEADER 46.0
#define WM_PANEL_ROW 40.0
#define WM_PANEL_FOOTER 24.0

@implementation WMPanelView
+ (CGFloat)contentHeightForRows:(NSUInteger)rows
{
    return WM_PANEL_HEADER + 4.0 + (CGFloat)MAX(rows, (NSUInteger)1) * WM_PANEL_ROW + WM_PANEL_FOOTER;
}

- (BOOL)isOpaque { return YES; }
- (BOOL)isFlipped { return YES; }

- (id)initWithFrame:(NSRect)frame
{
    self = [super initWithFrame:frame];
    if (self) {
        _participants = [[NSArray alloc] init];
        _status = [@"Starting" copy];
        _channel = [@"" copy];
        _footerHint = [@"" copy];
        [self setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable];
    }
    return self;
}

- (void)dealloc
{
    [_participants release]; [_status release]; [_channel release]; [_footerHint release];
    [super dealloc];
}

- (void)setAvatarCache:(WMAvatarCache *)cache { _avatarCache = cache; [self setNeedsDisplay:YES]; }
- (void)setClickThrough:(BOOL)value { _clickThrough = value; [self setNeedsDisplay:YES]; }
- (void)setFooterHint:(NSString *)hint
{
    [_footerHint release];
    _footerHint = [([hint isKindOfClass:[NSString class]] ? hint : @"") copy];
    [self setNeedsDisplay:YES];
}

- (void)setStatus:(NSString *)status channel:(NSString *)channel
{
    NSString *newStatus = [status isKindOfClass:[NSString class]] ? status : @"";
    NSString *newChannel = [channel isKindOfClass:[NSString class]] ? channel : @"";
    if ([newStatus isEqualToString:_status] && [newChannel isEqualToString:_channel]) return;
    [_status release]; _status = [newStatus copy];
    [_channel release]; _channel = [newChannel copy];
    [self setNeedsDisplay:YES];
}

- (void)setParticipants:(NSArray *)participants selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened
{
    NSArray *next = participants ? participants : [NSArray array];
    if ([next isEqualToArray:_participants] && muted == _selfMuted && deafened == _selfDeafened) return;
    [_participants release];
    _participants = [next copy];
    _selfMuted = muted; _selfDeafened = deafened;
    [self setNeedsDisplay:YES];
}

- (void)drawRect:(NSRect)dirtyRect
{
    (void)dirtyRect;
    NSRect bounds = [self bounds];
    CGFloat width = bounds.size.width, height = bounds.size.height;

    /* Window Maker / NeXTSTEP-inspired square metal panel. */
    [WMColor(0.16, 0.18, 0.21, 1.0) setFill];
    NSRectFill(bounds);
    NSRect inner = NSInsetRect(bounds, 2.0, 2.0);
    [WMColor(0.105, 0.12, 0.145, 1.0) setFill];
    NSRectFill(inner);

    NSDictionary *smallAttrs = WMTextAttributes([NSFont systemFontOfSize:9.0], WMColor(0.72, 0.76, 0.81, 1.0));
    NSDictionary *channelAttrs = WMTextAttributes([NSFont boldSystemFontOfSize:12.0], WMColor(0.96, 0.97, 0.98, 1.0));
    NSDictionary *nameAttrs = WMTextAttributes(WMNameFont(12.0), WMColor(0.94, 0.95, 0.97, 1.0));

    /* Header: channel (or connection status) in an inset well. */
    NSRect header = NSMakeRect(6.0, 6.0, width - 12.0, WM_PANEL_HEADER - 6.0);
    [WMColor(0.075, 0.09, 0.11, 1.0) setFill];
    NSRectFill(header);
    WMDrawBevel(header, WMColor(0.03, 0.04, 0.05, 1.0), WMColor(0.36, 0.40, 0.46, 1.0), 1.0);
    BOOL inVoice = [_channel length] > 0;
    NSString *title = inVoice ? _channel : @"Not in voice";
    NSString *selfState = _selfDeafened ? @"DEAFENED" : (_selfMuted ? @"MUTED" : @"");
    CGFloat badgeWidth = 0.0;
    if ([selfState length]) {
        NSDictionary *badgeAttrs = WMTextAttributes([NSFont boldSystemFontOfSize:8.5], WMColor(1.0, 1.0, 1.0, 1.0));
        NSSize size = [selfState sizeWithAttributes:badgeAttrs];
        NSRect badge = NSMakeRect(NSMaxX(header) - size.width - 16.0, NSMinY(header) + 7.0, size.width + 8.0, size.height + 2.0);
        [WMColor(0.80, 0.22, 0.23, 1.0) setFill];
        NSRectFill(badge);
        [selfState drawAtPoint:NSMakePoint(NSMinX(badge) + 4.0, NSMinY(badge) + 1.0) withAttributes:badgeAttrs];
        badgeWidth = badge.size.width + 8.0;
    }
    [WMStringFittingWidth(title, channelAttrs, header.size.width - 20.0 - badgeWidth)
        drawAtPoint:NSMakePoint(NSMinX(header) + 8.0, NSMinY(header) + 5.0) withAttributes:channelAttrs];
    [WMStringFittingWidth(_status, smallAttrs, header.size.width - 16.0)
        drawAtPoint:NSMakePoint(NSMinX(header) + 8.0, NSMinY(header) + 23.0) withAttributes:smallAttrs];

    /* Rows. */
    CGFloat top = WM_PANEL_HEADER + 4.0;
    NSUInteger capacity = (NSUInteger)MAX(1.0, floor((height - top - WM_PANEL_FOOTER) / WM_PANEL_ROW));
    NSUInteger count = [_participants count];
    NSUInteger visible = MIN(count, capacity);
    if (count > capacity && capacity > 0) visible = capacity - 1; /* leave a row for "+N more" */
    for (NSUInteger index = 0; index < visible; index++) {
        NSDictionary *person = [_participants objectAtIndex:index];
        BOOL speaking = [[person objectForKey:@"speaking"] boolValue];
        BOOL muted = [[person objectForKey:@"muted"] boolValue];
        BOOL deafened = [[person objectForKey:@"deafened"] boolValue];
        BOOL bot = [[person objectForKey:@"bot"] boolValue];
        BOOL isSelf = [[person objectForKey:@"self"] boolValue];
        NSString *name = [person objectForKey:@"name"];
        if (![name isKindOfClass:[NSString class]]) name = @"Discord user";

        NSRect row = NSMakeRect(6.0, top + (CGFloat)index * WM_PANEL_ROW, width - 12.0, WM_PANEL_ROW - 3.0);
        [(index % 2 ? WMColor(0.16, 0.18, 0.21, 1.0) : WMColor(0.145, 0.165, 0.195, 1.0)) setFill];
        NSRectFill(row);
        if (speaking) {
            [WMColor(0.26, 0.78, 0.42, 1.0) setStroke];
            NSBezierPath *active = [NSBezierPath bezierPathWithRect:NSInsetRect(row, 0.5, 0.5)];
            [active setLineWidth:1.2]; [active stroke];
        } else {
            WMDrawBevel(row, WMColor(0.23, 0.26, 0.30, 1.0), WMColor(0.07, 0.08, 0.10, 1.0), 0.7);
        }
        NSRect avatar = NSMakeRect(NSMinX(row) + 5.0, NSMinY(row) + 4.0, 29.0, 29.0);
        WMDrawAvatar(avatar, person, _avatarCache, YES);
        if (muted || deafened)
            WMDrawMuteMarker(NSMakeRect(NSMaxX(avatar) - 10.0, NSMaxY(avatar) - 11.0, 12.0, 12.0), deafened);

        NSString *displayName = isSelf ? [name stringByAppendingString:@"  (you)"] : name;
        [WMStringFittingWidth(displayName, nameAttrs, row.size.width - 100.0)
            drawAtPoint:NSMakePoint(NSMaxX(avatar) + 9.0, NSMinY(row) + 4.0) withAttributes:nameAttrs];
        NSString *state = speaking ? @"Speaking" : (deafened ? @"Deafened" : (muted ? @"Muted" : (bot ? @"Bot" : @"In voice")));
        NSDictionary *stateAttrs = WMTextAttributes([NSFont systemFontOfSize:9.0],
            speaking ? WMColor(0.43, 0.94, 0.58, 1.0) : ((muted || deafened) ? WMColor(1.0, 0.55, 0.50, 1.0) : WMColor(0.62, 0.67, 0.73, 1.0)));
        [state drawAtPoint:NSMakePoint(NSMaxX(avatar) + 9.0, NSMinY(row) + 21.0) withAttributes:stateAttrs];
    }
    if (count == 0) {
        NSString *empty = inVoice ? @"Waiting for participants…" : @"Join a voice channel in Discord";
        [empty drawAtPoint:NSMakePoint(14.0, top + 12.0) withAttributes:smallAttrs];
    }

    /* Footer. */
    NSString *footer = count > visible ?
        [NSString stringWithFormat:@"%lu in voice  ·  +%lu more", (unsigned long)count, (unsigned long)(count - visible)] :
        [NSString stringWithFormat:@"%lu in voice", (unsigned long)count];
    CGFloat footerY = height - WM_PANEL_FOOTER + 6.0;
    [footer drawAtPoint:NSMakePoint(10.0, footerY) withAttributes:smallAttrs];
    NSString *hint = _clickThrough ? @"PASS-THROUGH" : _footerHint;
    NSDictionary *hintAttrs = _clickThrough ?
        WMTextAttributes([NSFont boldSystemFontOfSize:9.0], WMColor(1.0, 0.76, 0.38, 1.0)) : smallAttrs;
    NSString *fitted = WMStringFittingWidth(hint, hintAttrs, width - 130.0);
    NSSize hintSize = [fitted sizeWithAttributes:hintAttrs];
    [fitted drawAtPoint:NSMakePoint(width - 10.0 - hintSize.width, footerY) withAttributes:hintAttrs];
}
@end
