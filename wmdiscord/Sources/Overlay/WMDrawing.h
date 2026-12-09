// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_DRAWING_H
#define WM_DRAWING_H

#import <AppKit/AppKit.h>
@class WMAvatarCache;

NSColor *WMColor(CGFloat red, CGFloat green, CGFloat blue, CGFloat alpha);
NSDictionary *WMTextAttributes(NSFont *font, NSColor *color);
/* Clip at composed-character boundaries, never inside a surrogate pair,
   combining sequence, flag or joined emoji. */
NSString *WMStringFittingWidth(NSString *string, NSDictionary *attributes, CGFloat width);
NSString *WMFirstComposedCharacter(NSString *string);
void WMDrawBevel(NSRect rect, NSColor *topLeft, NSColor *bottomRight, CGFloat width);
/* Circular avatar (or initial placeholder) with a speaking ring. */
void WMDrawAvatar(NSRect rect, NSDictionary *person, WMAvatarCache *cache, BOOL ringAlways);
/* Small red mute / deafen marker centred in rect. */
void WMDrawMuteMarker(NSRect rect, BOOL deafened);
/* Headset glyph used by the app icon. */
void WMDrawHeadset(NSRect rect, NSColor *color);
NSFont *WMNameFont(CGFloat size);
NSImage *WMApplicationIconImage(void);

#endif
