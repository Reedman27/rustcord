// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_RPC_TRANSPORT_H
#define WM_RPC_TRANSPORT_H

#import <Foundation/Foundation.h>
#include <pthread.h>
#include <stdint.h>

#define WM_RPC_MAX_FRAME (4U * 1024U * 1024U)

@protocol WMStopping <NSObject>
- (BOOL)isStopping;
@end

/* One connection to the local Discord client.  All methods except -interrupt
   run on the RPC worker thread. */
@protocol WMRPCTransport <NSObject>
- (NSString *)endpointDescription;
/* Connect (and, for IPC, send the HANDSHAKE frame). */
- (BOOL)open;
- (BOOL)sendObject:(NSDictionary *)object;
/* Next JSON message.  seconds <= 0 waits until data, close or stop.  Returns
   nil on close/error/stop; *timedOut is set when the wait expired. */
- (NSDictionary *)readObjectTimeout:(double)seconds timedOut:(BOOL *)timedOut;
/* Thread-safe: unblocks a reader by shutting the socket down. */
- (void)interrupt;
- (void)close;
@end

/* Discord's Unix-socket IPC: $XDG_RUNTIME_DIR/discord-ipc-N (plus Flatpak and
   Snap locations).  Frames: opcode (LE u32), length (LE u32), JSON. */
@interface WMIPCTransport : NSObject <WMRPCTransport>
{
@private
    NSString *_path;
    NSString *_clientID;
    id<WMStopping> _owner; /* assign */
    int _fd;
    pthread_mutex_t _mutex;
}
+ (NSArray *)candidatePaths;
- (id)initWithPath:(NSString *)path clientID:(NSString *)clientID owner:(id<WMStopping>)owner;
@end

/* Discord's local RPC websocket: ws://127.0.0.1:6463..6472/?v=1&client_id=...
   Discord checks the Origin header against the application's RPC origins. */
@interface WMWebSocketTransport : NSObject <WMRPCTransport>
{
@private
    unsigned short _port;
    NSString *_clientID;
    NSString *_origin;
    id<WMStopping> _owner; /* assign */
    int _fd;
    pthread_mutex_t _mutex;
    NSMutableData *_buffer;     /* bytes received but not yet decoded */
    NSMutableData *_fragments;  /* payload of a fragmented text message */
}
- (id)initWithPort:(unsigned short)port clientID:(NSString *)clientID origin:(NSString *)origin
             owner:(id<WMStopping>)owner;
@end

/* RFC 6455 framing, exposed for unit tests.  Client frames are always masked. */
NSData *WMWebSocketEncodeFrame(uint8_t opcode, NSData *payload, const uint8_t mask[4]);
/* Returns bytes consumed (>0), 0 if more data is needed, -1 on a protocol
   error.  Server frames must not be masked, but masked ones are decoded. */
long WMWebSocketDecodeFrame(const uint8_t *bytes, size_t length, uint8_t *opcode, BOOL *fin,
    NSData **payload);

#endif
