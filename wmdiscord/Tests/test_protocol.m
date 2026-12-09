// SPDX-License-Identifier: GPL-2.0-only
#import <Foundation/Foundation.h>
#import "../Sources/Discord/WMRPCTransport.h"
#import "../Sources/Platform/WMX11Watcher.h"
#include <X11/keysym.h>
#include <stdio.h>
#include <stdlib.h>

static int failures = 0;
static void Check(BOOL condition, const char *message)
{
    if (!condition) { fprintf(stderr, "FAIL: %s\n", message); failures++; }
}

int main(void)
{
    NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
    const uint8_t mask[4] = {0x12, 0x34, 0x56, 0x78};

    /* Round trips at the three length encodings (7-bit, 16-bit, 64-bit). */
    NSUInteger sizes[] = {0, 5, 125, 126, 300, 65535, 65536, 200000};
    for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); i++) {
        NSMutableData *payload = [NSMutableData dataWithLength:sizes[i]];
        for (NSUInteger j = 0; j < sizes[i]; j++) ((uint8_t *)[payload mutableBytes])[j] = (uint8_t)(j * 7);
        NSData *frame = WMWebSocketEncodeFrame(0x1, payload, mask);
        Check((((const uint8_t *)[frame bytes])[1] & 0x80) != 0, "client frames are masked");
        uint8_t opcode = 0; BOOL fin = NO; NSData *decoded = nil;
        long used = WMWebSocketDecodeFrame([frame bytes], [frame length], &opcode, &fin, &decoded);
        Check(used == (long)[frame length], "decoder consumes the whole frame");
        Check(opcode == 1 && fin, "opcode and FIN survive");
        Check([decoded isEqualToData:payload], "payload survives masking");
        Check(WMWebSocketDecodeFrame([frame bytes], [frame length] - 1, NULL, NULL, NULL) == 0,
            "a truncated frame asks for more data");
    }
    /* Unmasked server frame: {"a":1} */
    const uint8_t server[] = {0x81, 0x07, '{', '"', 'a', '"', ':', '1', '}'};
    NSData *text = nil; uint8_t op = 0; BOOL fin = NO;
    Check(WMWebSocketDecodeFrame(server, sizeof(server), &op, &fin, &text) == (long)sizeof(server), "server frame");
    Check([[[[NSString alloc] initWithData:text encoding:NSUTF8StringEncoding] autorelease] isEqualToString:@"{\"a\":1}"],
        "server frame text");
    const uint8_t reserved[] = {0xC1, 0x00};
    Check(WMWebSocketDecodeFrame(reserved, sizeof(reserved), NULL, NULL, NULL) < 0, "RSV bits are rejected");
    uint8_t huge[10] = {0x81, 127, 0, 0, 0, 0, 0x7F, 0xFF, 0xFF, 0xFF};
    Check(WMWebSocketDecodeFrame(huge, sizeof(huge), NULL, NULL, NULL) < 0, "frames over 4 MiB are rejected");

    unsigned int modifiers = 0; KeySym sym = 0;
    Check(WMParseHotkey(@"ctrl+alt+o", &modifiers, &sym) && sym == XK_o &&
        modifiers == (ControlMask | Mod1Mask), "ctrl+alt+o");
    Check(WMParseHotkey(@"Super + Shift + F9", &modifiers, &sym) && sym == XK_F9 &&
        modifiers == (Mod4Mask | ShiftMask), "super+shift+F9");
    Check(!WMParseHotkey(@"ctrl+banana+o", &modifiers, &sym), "unknown modifier is rejected");
    Check(!WMParseHotkey(@"", &modifiers, &sym), "empty hotkey disables it");

    [pool drain];
    if (failures) return 1;
    puts("PASS: websocket framing and hotkey parsing");
    return 0;
}
