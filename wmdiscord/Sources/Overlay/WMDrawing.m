// SPDX-License-Identifier: GPL-2.0-only
#import "WMDrawing.h"
#import "WMAvatarCache.h"

NSColor *WMColor(CGFloat red, CGFloat green, CGFloat blue, CGFloat alpha)
{
    return [NSColor colorWithCalibratedRed:red green:green blue:blue alpha:alpha];
}

NSDictionary *WMTextAttributes(NSFont *font, NSColor *color)
{
    return [NSDictionary dictionaryWithObjectsAndKeys:font, NSFontAttributeName,
        color, NSForegroundColorAttributeName, nil];
}

NSString *WMStringFittingWidth(NSString *string, NSDictionary *attributes, CGFloat width)
{
    if (![string isKindOfClass:[NSString class]]) return @"";
    if ([string sizeWithAttributes:attributes].width <= width) return string;
    NSString *ellipsis = @"…";
    NSUInteger end = 0;
    while (end < [string length]) {
        NSRange range = [string rangeOfComposedCharacterSequenceAtIndex:end];
        NSUInteger next = NSMaxRange(range);
        NSString *candidate = [[string substringToIndex:next] stringByAppendingString:ellipsis];
        if ([candidate sizeWithAttributes:attributes].width > width) break;
        end = next;
    }
    return end ? [[string substringToIndex:end] stringByAppendingString:ellipsis] : ellipsis;
}

NSString *WMFirstComposedCharacter(NSString *string)
{
    if (![string isKindOfClass:[NSString class]] || [string length] == 0) return @"?";
    return [string substringWithRange:[string rangeOfComposedCharacterSequenceAtIndex:0]];
}

void WMDrawBevel(NSRect rect, NSColor *topLeft, NSColor *bottomRight, CGFloat width)
{
    NSBezierPath *top = [NSBezierPath bezierPath];
    [top moveToPoint:NSMakePoint(NSMinX(rect), NSMinY(rect))];
    [top lineToPoint:NSMakePoint(NSMinX(rect), NSMaxY(rect))];
    [top lineToPoint:NSMakePoint(NSMaxX(rect), NSMaxY(rect))];
    [topLeft setStroke]; [top setLineWidth:width]; [top stroke];
    NSBezierPath *bottom = [NSBezierPath bezierPath];
    [bottom moveToPoint:NSMakePoint(NSMaxX(rect), NSMaxY(rect))];
    [bottom lineToPoint:NSMakePoint(NSMaxX(rect), NSMinY(rect))];
    [bottom lineToPoint:NSMakePoint(NSMinX(rect), NSMinY(rect))];
    [bottomRight setStroke]; [bottom setLineWidth:width]; [bottom stroke];
}

NSFont *WMNameFont(CGFloat size)
{
    static NSMutableDictionary *cache = nil;
    if (!cache) cache = [[NSMutableDictionary alloc] init];
    NSNumber *key = [NSNumber numberWithDouble:size];
    NSFont *font = [cache objectForKey:key];
    if (!font) {
        font = [NSFont fontWithName:@"NotoSans-Regular" size:size];
        if (!font) font = [NSFont userFontOfSize:size];
        if (!font) font = [NSFont systemFontOfSize:size];
        [cache setObject:font forKey:key];
    }
    return font;
}

void WMDrawAvatar(NSRect rect, NSDictionary *person, WMAvatarCache *cache, BOOL ringAlways)
{
    BOOL speaking = [[person objectForKey:@"speaking"] boolValue];
    NSString *name = [person objectForKey:@"name"];
    NSString *userID = [person objectForKey:@"id"];
    NSString *avatarHash = [person objectForKey:@"avatar"];
    if (![name isKindOfClass:[NSString class]]) name = @"?";
    NSImage *image = nil;
    if ([userID isKindOfClass:[NSString class]] && [avatarHash isKindOfClass:[NSString class]])
        image = [cache imageForUserID:userID avatarHash:avatarHash];
    NSBezierPath *circle = [NSBezierPath bezierPathWithOvalInRect:rect];
    if (image) {
        [NSGraphicsContext saveGraphicsState];
        [circle addClip];
        [image drawInRect:rect fromRect:NSZeroRect operation:NSCompositeSourceOver fraction:1.0];
        [NSGraphicsContext restoreGraphicsState];
    } else {
        [WMColor(0.35, 0.40, 0.95, 1.0) setFill];
        [circle fill];
        NSString *initial = [WMFirstComposedCharacter(name) uppercaseString];
        NSDictionary *attrs = WMTextAttributes([NSFont boldSystemFontOfSize:rect.size.height * 0.42],
            WMColor(1.0, 1.0, 1.0, 1.0));
        NSSize size = [initial sizeWithAttributes:attrs];
        [initial drawAtPoint:NSMakePoint(NSMidX(rect) - size.width / 2.0, NSMidY(rect) - size.height / 2.0)
            withAttributes:attrs];
    }
    if (speaking || ringAlways) {
        NSBezierPath *ring = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(rect, 1.0, 1.0)];
        [(speaking ? WMColor(0.26, 0.86, 0.42, 1.0) : WMColor(0.45, 0.50, 0.56, 1.0)) setStroke];
        [ring setLineWidth:speaking ? 2.2 : 0.8];
        [ring stroke];
    }
}

void WMDrawMuteMarker(NSRect rect, BOOL deafened)
{
    NSBezierPath *dot = [NSBezierPath bezierPathWithOvalInRect:rect];
    [WMColor(0.93, 0.26, 0.27, 1.0) setFill];
    [dot fill];
    NSString *letter = deafened ? @"D" : @"M";
    NSDictionary *attrs = WMTextAttributes([NSFont boldSystemFontOfSize:rect.size.height * 0.62],
        WMColor(1.0, 1.0, 1.0, 1.0));
    NSSize size = [letter sizeWithAttributes:attrs];
    [letter drawAtPoint:NSMakePoint(NSMidX(rect) - size.width / 2.0, NSMidY(rect) - size.height / 2.0)
        withAttributes:attrs];
}

void WMDrawHeadset(NSRect rect, NSColor *color)
{
    CGFloat w = rect.size.width, h = rect.size.height;
    CGFloat x = rect.origin.x, y = rect.origin.y;
    NSBezierPath *band = [NSBezierPath bezierPath];
    [band appendBezierPathWithArcWithCenter:NSMakePoint(x + w / 2.0, y + h * 0.42)
        radius:w * 0.38 startAngle:0.0 endAngle:180.0];
    [band setLineWidth:MAX(2.0, w * 0.09)];
    [color setStroke];
    [band stroke];
    [color setFill];
    NSRectFill(NSMakeRect(x + w * 0.08, y + h * 0.12, w * 0.20, h * 0.34));
    NSRectFill(NSMakeRect(x + w * 0.72, y + h * 0.12, w * 0.20, h * 0.34));
}

NSImage *WMApplicationIconImage(void)
{
    NSImage *image = [[[NSImage alloc] initWithSize:NSMakeSize(48.0, 48.0)] autorelease];
    [image lockFocus];
    NSRect bounds = NSMakeRect(0.0, 0.0, 48.0, 48.0);
    NSBezierPath *disc = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(bounds, 2.0, 2.0)];
    [WMColor(0.35, 0.40, 0.95, 1.0) setFill];
    [disc fill];
    WMDrawHeadset(NSInsetRect(bounds, 10.0, 10.0), WMColor(1.0, 1.0, 1.0, 1.0));
    [image unlockFocus];
    return image;
}
