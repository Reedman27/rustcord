// SPDX-License-Identifier: GPL-2.0-only
#import "WMGameOverlayView.h"
#import "WMDrawing.h"

#define WM_GO_ROW 32.0
#define WM_GO_AVATAR 26.0
#define WM_GO_PILL_H 20.0
#define WM_GO_MAX_W 300.0

@implementation WMGameOverlayView
- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return YES; }

- (id)initWithFrame:(NSRect)frame
{
    self = [super initWithFrame:frame];
    if (self) {
        _rows = [[NSArray alloc] init];
        _widths = [[NSArray alloc] init];
    }
    return self;
}

- (void)dealloc
{
    [_rows release]; [_widths release]; [_banner release];
    [super dealloc];
}

- (void)setAvatarCache:(WMAvatarCache *)cache { _avatarCache = cache; }
- (void)setAlignRight:(BOOL)alignRight
{
    if (_alignRight != alignRight) { _alignRight = alignRight; [self setNeedsDisplay:YES]; }
}

+ (NSDictionary *)_nameAttributes
{
    return WMTextAttributes(WMNameFont(12.0), WMColor(1.0, 1.0, 1.0, 1.0));
}

- (BOOL)setParticipants:(NSArray *)participants onlySpeaking:(BOOL)onlySpeaking maxRows:(NSUInteger)maxRows
              selfMuted:(BOOL)muted selfDeafened:(BOOL)deafened
{
    NSMutableArray *rows = [NSMutableArray array];
    for (NSDictionary *person in participants) {
        if (onlySpeaking && ![[person objectForKey:@"speaking"] boolValue]) continue;
        [rows addObject:person];
    }
    if (maxRows < 1) maxRows = 1;
    NSUInteger hidden = 0;
    if ([rows count] > maxRows) {
        hidden = [rows count] - (maxRows - 1);
        [rows removeObjectsInRange:NSMakeRange(maxRows - 1, [rows count] - (maxRows - 1))];
    }
    NSString *banner = deafened ? @"DEAFENED" : (muted ? @"MUTED" : nil);
    if (hidden == _hiddenCount && [rows isEqualToArray:_rows] &&
        ((banner == nil && _banner == nil) || [banner isEqualToString:_banner])) return NO;

    NSDictionary *attrs = [[self class] _nameAttributes];
    NSMutableArray *widths = [NSMutableArray array];
    for (NSDictionary *person in rows) {
        NSString *name = [person objectForKey:@"name"];
        if (![name isKindOfClass:[NSString class]]) name = @"?";
        NSString *fitted = WMStringFittingWidth(name, attrs, WM_GO_MAX_W - 70.0);
        CGFloat width = WM_GO_AVATAR + 8.0 + [fitted sizeWithAttributes:attrs].width + 12.0;
        if ([[person objectForKey:@"muted"] boolValue] || [[person objectForKey:@"deafened"] boolValue]) width += 16.0;
        [widths addObject:[NSNumber numberWithDouble:ceil(width + 4.0)]];
    }
    [_rows release]; _rows = [rows copy];
    [_widths release]; _widths = [widths copy];
    [_banner release]; _banner = [banner copy];
    _bannerWidth = banner ? ceil([banner sizeWithAttributes:WMTextAttributes([NSFont boldSystemFontOfSize:10.0],
        WMColor(1, 1, 1, 1))].width + 20.0) : 0.0;
    _hiddenCount = hidden;
    [self setNeedsDisplay:YES];
    return YES;
}

- (BOOL)hasContent { return [_rows count] > 0 || _banner != nil; }

- (NSUInteger)_lineCount
{
    return [_rows count] + (_banner ? 1 : 0) + (_hiddenCount ? 1 : 0);
}

- (NSSize)preferredSize
{
    CGFloat width = MAX(_bannerWidth, 60.0);
    for (NSNumber *w in _widths) width = MAX(width, [w doubleValue]);
    return NSMakeSize(ceil(MIN(width, WM_GO_MAX_W)) + 2.0, MAX(1.0, (CGFloat)[self _lineCount] * WM_GO_ROW));
}

/* Row geometry in view (= window, flipped) coordinates. */
- (CGFloat)_xForWidth:(CGFloat)width
{
    return _alignRight ? floor([self bounds].size.width - width - 1.0) : 1.0;
}

- (int)shapeParts:(WMX11ShapePart *)parts max:(int)max
{
    int count = 0;
    CGFloat y = 0.0;
    #define WM_ADD(px, py, pw, ph, e) do { if (count < max) { \
        parts[count].x = (short)(px); parts[count].y = (short)(py); \
        parts[count].width = (unsigned short)(pw); parts[count].height = (unsigned short)(ph); \
        parts[count].ellipse = (e); count++; } } while (0)
    if (_banner) {
        CGFloat x = [self _xForWidth:_bannerWidth];
        WM_ADD(x + WM_GO_PILL_H / 2.0, y + 6.0, _bannerWidth - WM_GO_PILL_H, WM_GO_PILL_H, 0);
        WM_ADD(x, y + 6.0, WM_GO_PILL_H, WM_GO_PILL_H, 1);
        WM_ADD(x + _bannerWidth - WM_GO_PILL_H, y + 6.0, WM_GO_PILL_H, WM_GO_PILL_H, 1);
        y += WM_GO_ROW;
    }
    for (NSUInteger i = 0; i < [_rows count]; i++) {
        CGFloat width = [[_widths objectAtIndex:i] doubleValue];
        CGFloat x = [self _xForWidth:width];
        /* Avatar circle (with a pixel of slack for the speaking ring). */
        WM_ADD(x, y + 2.0, WM_GO_AVATAR + 2.0, WM_GO_AVATAR + 2.0, 1);
        /* Name pill: body from behind the avatar plus a rounded right end. */
        CGFloat pillLeft = x + WM_GO_AVATAR / 2.0;
        CGFloat pillRight = x + width;
        WM_ADD(pillLeft, y + 6.0, pillRight - pillLeft - WM_GO_PILL_H / 2.0, WM_GO_PILL_H, 0);
        WM_ADD(pillRight - WM_GO_PILL_H, y + 6.0, WM_GO_PILL_H, WM_GO_PILL_H, 1);
        y += WM_GO_ROW;
    }
    if (_hiddenCount) {
        CGFloat x = [self _xForWidth:46.0];
        WM_ADD(x + WM_GO_PILL_H / 2.0, y + 6.0, 46.0 - WM_GO_PILL_H, WM_GO_PILL_H, 0);
        WM_ADD(x, y + 6.0, WM_GO_PILL_H, WM_GO_PILL_H, 1);
        WM_ADD(x + 46.0 - WM_GO_PILL_H, y + 6.0, WM_GO_PILL_H, WM_GO_PILL_H, 1);
    }
    #undef WM_ADD
    return count;
}

static void WMFillPill(NSRect rect, NSColor *color)
{
    CGFloat r = rect.size.height / 2.0;
    [color setFill];
    NSRectFill(NSMakeRect(NSMinX(rect) + r, NSMinY(rect), rect.size.width - 2.0 * r, rect.size.height));
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(NSMinX(rect), NSMinY(rect), 2.0 * r, 2.0 * r)] fill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(NSMaxX(rect) - 2.0 * r, NSMinY(rect), 2.0 * r, 2.0 * r)] fill];
}

- (void)drawRect:(NSRect)dirtyRect
{
    (void)dirtyRect;
    /* Pixels outside the shape are never shown; fill with the pill colour so
       anti-aliased edges blend into the pill rather than into black. */
    NSColor *pill = WMColor(0.12, 0.13, 0.15, 1.0);
    [pill setFill];
    NSRectFill([self bounds]);
    NSDictionary *nameAttrs = [[self class] _nameAttributes];
    CGFloat y = 0.0;
    if (_banner) {
        CGFloat x = [self _xForWidth:_bannerWidth];
        WMFillPill(NSMakeRect(x, y + 6.0, _bannerWidth, WM_GO_PILL_H), WMColor(0.80, 0.22, 0.23, 1.0));
        NSDictionary *attrs = WMTextAttributes([NSFont boldSystemFontOfSize:10.0], WMColor(1, 1, 1, 1));
        NSSize size = [_banner sizeWithAttributes:attrs];
        [_banner drawAtPoint:NSMakePoint(x + (_bannerWidth - size.width) / 2.0, y + 6.0 + (WM_GO_PILL_H - size.height) / 2.0)
            withAttributes:attrs];
        y += WM_GO_ROW;
    }
    for (NSUInteger i = 0; i < [_rows count]; i++) {
        NSDictionary *person = [_rows objectAtIndex:i];
        CGFloat width = [[_widths objectAtIndex:i] doubleValue];
        CGFloat x = [self _xForWidth:width];
        BOOL speaking = [[person objectForKey:@"speaking"] boolValue];
        BOOL muted = [[person objectForKey:@"muted"] boolValue];
        BOOL deafened = [[person objectForKey:@"deafened"] boolValue];
        NSString *name = [person objectForKey:@"name"];
        if (![name isKindOfClass:[NSString class]]) name = @"?";
        NSRect avatar = NSMakeRect(x + 1.0, y + 3.0, WM_GO_AVATAR, WM_GO_AVATAR);
        WMDrawAvatar(avatar, person, _avatarCache, NO);
        CGFloat textX = NSMaxX(avatar) + 7.0;
        NSString *fitted = WMStringFittingWidth(name, nameAttrs, WM_GO_MAX_W - 70.0);
        NSDictionary *attrs = speaking ? nameAttrs :
            WMTextAttributes(WMNameFont(12.0), WMColor(0.86, 0.87, 0.89, 1.0));
        NSSize size = [fitted sizeWithAttributes:attrs];
        [fitted drawAtPoint:NSMakePoint(textX, y + 6.0 + (WM_GO_PILL_H - size.height) / 2.0) withAttributes:attrs];
        if (muted || deafened)
            WMDrawMuteMarker(NSMakeRect(textX + size.width + 5.0, y + 10.0, 12.0, 12.0), deafened);
        y += WM_GO_ROW;
    }
    if (_hiddenCount) {
        CGFloat x = [self _xForWidth:46.0];
        NSString *more = [NSString stringWithFormat:@"+%lu", (unsigned long)_hiddenCount];
        NSDictionary *attrs = WMTextAttributes([NSFont boldSystemFontOfSize:10.0], WMColor(0.86, 0.87, 0.89, 1.0));
        NSSize size = [more sizeWithAttributes:attrs];
        [more drawAtPoint:NSMakePoint(x + (46.0 - size.width) / 2.0, y + 6.0 + (WM_GO_PILL_H - size.height) / 2.0)
            withAttributes:attrs];
    }
}
@end
