// SPDX-License-Identifier: GPL-2.0-only
#import "WMRPCTransport.h"

#include <sys/socket.h>
#include <sys/un.h>
#include <sys/stat.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <poll.h>
#include <unistd.h>
#include <errno.h>
#include <string.h>
#include <stdlib.h>
#include <time.h>

static void WMLog(NSString *message)
{
    const char *text = [message UTF8String];
    fprintf(stderr, "[WMDiscord] %s\n", text ? text : "(message)");
}

static double WMNowSeconds(void)
{
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
}

static void WMPutLE32(uint8_t *out, uint32_t value)
{
    out[0] = (uint8_t)(value & 0xFF); out[1] = (uint8_t)((value >> 8) & 0xFF);
    out[2] = (uint8_t)((value >> 16) & 0xFF); out[3] = (uint8_t)((value >> 24) & 0xFF);
}

static uint32_t WMGetLE32(const uint8_t *in)
{
    return (uint32_t)in[0] | ((uint32_t)in[1] << 8) | ((uint32_t)in[2] << 16) | ((uint32_t)in[3] << 24);
}

static void WMRandomBytes(uint8_t *out, size_t length)
{
    if (getentropy(out, length) == 0) return;
    for (size_t i = 0; i < length; i++) out[i] = (uint8_t)(rand() & 0xFF);
}

static NSString *WMBase64(const uint8_t *bytes, size_t length)
{
    static const char table[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    NSMutableString *out = [NSMutableString string];
    for (size_t i = 0; i < length; i += 3) {
        uint32_t chunk = (uint32_t)bytes[i] << 16;
        if (i + 1 < length) chunk |= (uint32_t)bytes[i + 1] << 8;
        if (i + 2 < length) chunk |= bytes[i + 2];
        [out appendFormat:@"%c%c%c%c", table[(chunk >> 18) & 63], table[(chunk >> 12) & 63],
            i + 1 < length ? table[(chunk >> 6) & 63] : '=', i + 2 < length ? table[chunk & 63] : '='];
    }
    return out;
}

/* Wait until fd is readable.  1 ready, 0 timeout, -1 error/stop. */
static int WMWaitReadable(int fd, id<WMStopping> owner, double seconds)
{
    double deadline = seconds > 0 ? WMNowSeconds() + seconds : 0;
    for (;;) {
        if ([owner isStopping]) return -1;
        int slice = 250;
        if (seconds > 0) {
            double left = deadline - WMNowSeconds();
            if (left <= 0) return 0;
            if (left * 1000.0 < slice) slice = (int)(left * 1000.0) + 1;
        }
        struct pollfd pfd;
        pfd.fd = fd; pfd.events = POLLIN; pfd.revents = 0;
        int ready = poll(&pfd, 1, slice);
        if (ready < 0 && errno == EINTR) continue;
        if (ready < 0) return -1;
        if (ready == 0) continue;
        if (pfd.revents & POLLNVAL) return -1;
        if ((pfd.revents & (POLLERR | POLLHUP)) && !(pfd.revents & POLLIN)) return -1;
        return 1;
    }
}

static BOOL WMWriteAll(int fd, const void *bytes, size_t length)
{
    const uint8_t *cursor = (const uint8_t *)bytes;
    size_t written = 0;
    while (written < length) {
        ssize_t count = send(fd, cursor + written, length - written, MSG_NOSIGNAL);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return NO;
        written += (size_t)count;
    }
    return YES;
}

static NSData *WMJSONData(NSDictionary *object)
{
    NSError *error = nil;
    NSData *payload = [NSJSONSerialization dataWithJSONObject:object options:0 error:&error];
    if (!payload || [payload length] > WM_RPC_MAX_FRAME) {
        WMLog([NSString stringWithFormat:@"Could not serialize RPC message: %@", error]);
        return nil;
    }
    return payload;
}

static NSDictionary *WMParseJSONObject(NSData *data)
{
    if ([data length] == 0) return nil;
    NSError *error = nil;
    id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:&error];
    if (![parsed isKindOfClass:[NSDictionary class]]) {
        WMLog([NSString stringWithFormat:@"Ignoring non-object RPC message (%@)", error ? [error localizedDescription] : @"not a JSON object"]);
        return nil;
    }
    return parsed;
}

/* ---- IPC ---- */

@interface WMIPCTransport (Private)
- (BOOL)_sendOpcode:(uint32_t)opcode payload:(NSData *)payload;
- (BOOL)_readExact:(uint8_t *)buffer length:(size_t)length timeout:(double)seconds timedOut:(BOOL *)timedOut;
@end

@interface WMWebSocketTransport (Private)
- (BOOL)_sendFrame:(uint8_t)opcode payload:(NSData *)payload;
@end

@implementation WMIPCTransport

+ (NSArray *)candidatePaths
{
    NSMutableArray *directories = [NSMutableArray array];
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    if (runtime && runtime[0]) {
        NSString *base = [NSString stringWithUTF8String:runtime];
        [directories addObject:base];
        /* Flatpak and Snap builds of Discord put the socket here. */
        [directories addObject:[base stringByAppendingPathComponent:@"app/com.discordapp.Discord"]];
        [directories addObject:[base stringByAppendingPathComponent:@"app/com.discordapp.DiscordCanary"]];
        [directories addObject:[base stringByAppendingPathComponent:@"snap.discord"]];
    }
    const char *names[] = {"TMPDIR", "TMP", "TEMP"};
    for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
        const char *value = getenv(names[i]);
        if (value && value[0]) [directories addObject:[NSString stringWithUTF8String:value]];
    }
    [directories addObject:@"/tmp"];

    NSMutableArray *paths = [NSMutableArray array];
    for (NSString *directory in directories) {
        for (int index = 0; index < 10; index++) {
            NSString *path = [directory stringByAppendingPathComponent:
                [NSString stringWithFormat:@"discord-ipc-%d", index]];
            struct stat info;
            if (lstat([path fileSystemRepresentation], &info) != 0 || !S_ISSOCK(info.st_mode)) continue;
            if (info.st_uid != getuid()) continue; /* never talk to another user's socket */
            if (![paths containsObject:path]) [paths addObject:path];
        }
    }
    return paths;
}

- (id)initWithPath:(NSString *)path clientID:(NSString *)clientID owner:(id<WMStopping>)owner
{
    self = [super init];
    if (self) {
        _path = [path copy];
        _clientID = [clientID copy];
        _owner = owner;
        _fd = -1;
        pthread_mutex_init(&_mutex, NULL);
    }
    return self;
}

- (void)dealloc
{
    [self close];
    [_path release]; [_clientID release];
    pthread_mutex_destroy(&_mutex);
    [super dealloc];
}

- (NSString *)endpointDescription { return [NSString stringWithFormat:@"IPC %@", _path]; }

- (BOOL)open
{
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return NO;
    struct sockaddr_un address;
    memset(&address, 0, sizeof(address));
    address.sun_family = AF_UNIX;
    const char *socketPath = [_path fileSystemRepresentation];
    if (strlen(socketPath) >= sizeof(address.sun_path)) { close(fd); return NO; }
    memcpy(address.sun_path, socketPath, strlen(socketPath) + 1);
    if (connect(fd, (struct sockaddr *)&address, sizeof(address)) != 0) { close(fd); return NO; }
    pthread_mutex_lock(&_mutex);
    _fd = fd;
    pthread_mutex_unlock(&_mutex);
    NSDictionary *handshake = [NSDictionary dictionaryWithObjectsAndKeys:
        [NSNumber numberWithInt:1], @"v", _clientID, @"client_id", nil];
    return [self _sendOpcode:0 payload:WMJSONData(handshake)];
}

- (BOOL)_sendOpcode:(uint32_t)opcode payload:(NSData *)payload
{
    if (!payload || _fd < 0) return NO;
    uint8_t header[8];
    WMPutLE32(header, opcode);
    WMPutLE32(header + 4, (uint32_t)[payload length]);
    return WMWriteAll(_fd, header, sizeof(header)) && WMWriteAll(_fd, [payload bytes], [payload length]);
}

- (BOOL)sendObject:(NSDictionary *)object
{
    return [self _sendOpcode:1 payload:WMJSONData(object)];
}

- (BOOL)_readExact:(uint8_t *)buffer length:(size_t)length timeout:(double)seconds timedOut:(BOOL *)timedOut
{
    size_t received = 0;
    while (received < length) {
        /* The timeout only applies before the first byte of a frame. */
        int ready = WMWaitReadable(_fd, _owner, received == 0 ? seconds : 0);
        if (ready == 0) { if (timedOut) *timedOut = YES; return NO; }
        if (ready < 0) return NO;
        ssize_t count = recv(_fd, buffer + received, length - received, 0);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) {
            if (count == 0) WMLog(@"Discord closed the IPC connection");
            return NO;
        }
        received += (size_t)count;
    }
    return YES;
}

- (NSDictionary *)readObjectTimeout:(double)seconds timedOut:(BOOL *)timedOut
{
    if (timedOut) *timedOut = NO;
    for (;;) {
        if (_fd < 0) return nil;
        uint8_t header[8];
        if (![self _readExact:header length:8 timeout:seconds timedOut:timedOut]) return nil;
        uint32_t opcode = WMGetLE32(header), length = WMGetLE32(header + 4);
        if (length > WM_RPC_MAX_FRAME) {
            WMLog([NSString stringWithFormat:@"Rejected oversized IPC frame (%u bytes)", length]);
            return nil;
        }
        NSMutableData *payload = [NSMutableData dataWithLength:length];
        if (length && ![self _readExact:[payload mutableBytes] length:length timeout:0 timedOut:NULL]) return nil;
        switch (opcode) {
        case 1: { /* FRAME */
            NSDictionary *object = WMParseJSONObject(payload);
            if (object) return object;
            break;
        }
        case 2: { /* CLOSE */
            NSDictionary *close = WMParseJSONObject(payload);
            WMLog([NSString stringWithFormat:@"Discord closed IPC: code=%@ message=%@",
                [close objectForKey:@"code"] ? [close objectForKey:@"code"] : @"?",
                [close objectForKey:@"message"] ? [close objectForKey:@"message"] : @"?"]);
            return nil;
        }
        case 3: /* PING -> PONG with the same payload */
            if (![self _sendOpcode:4 payload:payload]) return nil;
            break;
        default:
            break;
        }
    }
}

- (void)interrupt
{
    pthread_mutex_lock(&_mutex);
    if (_fd >= 0) shutdown(_fd, SHUT_RDWR);
    pthread_mutex_unlock(&_mutex);
}

- (void)close
{
    pthread_mutex_lock(&_mutex);
    if (_fd >= 0) { close(_fd); _fd = -1; }
    pthread_mutex_unlock(&_mutex);
}
@end

/* ---- WebSocket framing ---- */

NSData *WMWebSocketEncodeFrame(uint8_t opcode, NSData *payload, const uint8_t mask[4])
{
    size_t length = [payload length];
    NSMutableData *frame = [NSMutableData dataWithCapacity:length + 14];
    uint8_t header[14];
    size_t headerLength = 0;
    header[headerLength++] = (uint8_t)(0x80 | (opcode & 0x0F)); /* FIN */
    if (length < 126) {
        header[headerLength++] = (uint8_t)(0x80 | length);
    } else if (length <= 0xFFFF) {
        header[headerLength++] = 0x80 | 126;
        header[headerLength++] = (uint8_t)(length >> 8);
        header[headerLength++] = (uint8_t)(length & 0xFF);
    } else {
        header[headerLength++] = 0x80 | 127;
        for (int i = 7; i >= 0; i--) header[headerLength++] = (uint8_t)(((uint64_t)length >> (8 * i)) & 0xFF);
    }
    memcpy(header + headerLength, mask, 4);
    headerLength += 4;
    [frame appendBytes:header length:headerLength];
    const uint8_t *source = (const uint8_t *)[payload bytes];
    uint8_t chunk[512];
    for (size_t offset = 0; offset < length; offset += sizeof(chunk)) {
        size_t count = MIN(sizeof(chunk), length - offset);
        for (size_t i = 0; i < count; i++) chunk[i] = source[offset + i] ^ mask[(offset + i) & 3];
        [frame appendBytes:chunk length:count];
    }
    return frame;
}

long WMWebSocketDecodeFrame(const uint8_t *bytes, size_t length, uint8_t *opcode, BOOL *fin,
    NSData **payload)
{
    if (length < 2) return 0;
    if (bytes[0] & 0x70) return -1; /* no extensions negotiated */
    BOOL masked = (bytes[1] & 0x80) != 0;
    uint64_t payloadLength = bytes[1] & 0x7F;
    size_t offset = 2;
    if (payloadLength == 126) {
        if (length < 4) return 0;
        payloadLength = ((uint64_t)bytes[2] << 8) | bytes[3];
        offset = 4;
    } else if (payloadLength == 127) {
        if (length < 10) return 0;
        payloadLength = 0;
        for (int i = 0; i < 8; i++) payloadLength = (payloadLength << 8) | bytes[2 + i];
        offset = 10;
    }
    if (payloadLength > WM_RPC_MAX_FRAME) return -1;
    uint8_t mask[4] = {0, 0, 0, 0};
    if (masked) {
        if (length < offset + 4) return 0;
        memcpy(mask, bytes + offset, 4);
        offset += 4;
    }
    if (length < offset + payloadLength) return 0;
    NSMutableData *data = [NSMutableData dataWithBytes:bytes + offset length:(NSUInteger)payloadLength];
    if (masked) {
        uint8_t *p = (uint8_t *)[data mutableBytes];
        for (uint64_t i = 0; i < payloadLength; i++) p[i] ^= mask[i & 3];
    }
    if (opcode) *opcode = bytes[0] & 0x0F;
    if (fin) *fin = (bytes[0] & 0x80) != 0;
    if (payload) *payload = data;
    return (long)(offset + payloadLength);
}

/* ---- WebSocket transport ---- */

@implementation WMWebSocketTransport

- (id)initWithPort:(unsigned short)port clientID:(NSString *)clientID origin:(NSString *)origin
             owner:(id<WMStopping>)owner
{
    self = [super init];
    if (self) {
        _port = port;
        _clientID = [clientID copy];
        _origin = [origin copy];
        _owner = owner;
        _fd = -1;
        _buffer = [[NSMutableData alloc] init];
        _fragments = [[NSMutableData alloc] init];
        pthread_mutex_init(&_mutex, NULL);
    }
    return self;
}

- (void)dealloc
{
    [self close];
    [_clientID release]; [_origin release]; [_buffer release]; [_fragments release];
    pthread_mutex_destroy(&_mutex);
    [super dealloc];
}

- (NSString *)endpointDescription
{
    return [NSString stringWithFormat:@"websocket 127.0.0.1:%u", (unsigned)_port];
}

- (BOOL)open
{
    int fd = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return NO;
    struct sockaddr_in address;
    memset(&address, 0, sizeof(address));
    address.sin_family = AF_INET;
    address.sin_port = htons(_port);
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(fd, (struct sockaddr *)&address, sizeof(address)) != 0) { close(fd); return NO; }
    int one = 1;
    (void)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    pthread_mutex_lock(&_mutex);
    _fd = fd;
    pthread_mutex_unlock(&_mutex);

    uint8_t keyBytes[16];
    WMRandomBytes(keyBytes, sizeof(keyBytes));
    NSString *request = [NSString stringWithFormat:
        @"GET /?v=1&client_id=%@&encoding=json HTTP/1.1\r\n"
        @"Host: 127.0.0.1:%u\r\n"
        @"Upgrade: websocket\r\n"
        @"Connection: Upgrade\r\n"
        @"Sec-WebSocket-Key: %@\r\n"
        @"Sec-WebSocket-Version: 13\r\n"
        @"Origin: %@\r\n"
        @"User-Agent: WMDiscord/0.4.0\r\n\r\n",
        _clientID, (unsigned)_port, WMBase64(keyBytes, sizeof(keyBytes)), _origin];
    const char *bytes = [request UTF8String];
    if (!WMWriteAll(fd, bytes, strlen(bytes))) return NO;

    /* Read the HTTP response head; keep any bytes after it (an early frame). */
    double deadline = WMNowSeconds() + 5.0;
    for (;;) {
        const char *data = (const char *)[_buffer bytes];
        size_t length = [_buffer length];
        const char *end = NULL;
        for (size_t i = 3; i < length; i++)
            if (data[i - 3] == '\r' && data[i - 2] == '\n' && data[i - 1] == '\r' && data[i] == '\n') {
                end = data + i + 1; break;
            }
        if (end) {
            size_t headLength = (size_t)(end - data);
            NSString *head = [[[NSString alloc] initWithBytes:data length:headLength
                encoding:NSISOLatin1StringEncoding] autorelease];
            NSString *statusLine = [[head componentsSeparatedByString:@"\r\n"] objectAtIndex:0];
            [_buffer replaceBytesInRange:NSMakeRange(0, headLength) withBytes:NULL length:0];
            if (![statusLine hasPrefix:@"HTTP/1.1 101"]) {
                WMLog([NSString stringWithFormat:@"Port %u refused the websocket upgrade: %@", (unsigned)_port, statusLine]);
                return NO;
            }
            return YES;
        }
        if (length > 16384) return NO;
        double left = deadline - WMNowSeconds();
        if (left <= 0) return NO;
        int ready = WMWaitReadable(fd, _owner, left);
        if (ready <= 0) return NO;
        uint8_t chunk[4096];
        ssize_t count = recv(fd, chunk, sizeof(chunk), 0);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return NO;
        [_buffer appendBytes:chunk length:(NSUInteger)count];
    }
}

- (BOOL)_sendFrame:(uint8_t)opcode payload:(NSData *)payload
{
    if (_fd < 0) return NO;
    uint8_t mask[4];
    WMRandomBytes(mask, sizeof(mask));
    NSData *frame = WMWebSocketEncodeFrame(opcode, payload ? payload : [NSData data], mask);
    return WMWriteAll(_fd, [frame bytes], [frame length]);
}

- (BOOL)sendObject:(NSDictionary *)object
{
    NSData *payload = WMJSONData(object);
    return payload ? [self _sendFrame:0x1 payload:payload] : NO;
}

- (NSDictionary *)readObjectTimeout:(double)seconds timedOut:(BOOL *)timedOut
{
    if (timedOut) *timedOut = NO;
    for (;;) {
        if (_fd < 0) return nil;
        uint8_t opcode = 0;
        BOOL fin = NO;
        NSData *payload = nil;
        long consumed = WMWebSocketDecodeFrame((const uint8_t *)[_buffer bytes], [_buffer length],
            &opcode, &fin, &payload);
        if (consumed < 0) {
            WMLog(@"Websocket protocol error from Discord");
            return nil;
        }
        if (consumed > 0) {
            [_buffer replaceBytesInRange:NSMakeRange(0, (NSUInteger)consumed) withBytes:NULL length:0];
            switch (opcode) {
            case 0x0: /* continuation */
            case 0x1: /* text */
            case 0x2: /* binary */
                if ([_fragments length] + [payload length] > WM_RPC_MAX_FRAME) return nil;
                [_fragments appendData:payload];
                if (fin) {
                    NSData *message = [[_fragments copy] autorelease];
                    [_fragments setLength:0];
                    NSDictionary *object = WMParseJSONObject(message);
                    if (object) return object;
                }
                break;
            case 0x8: { /* close */
                uint16_t code = [payload length] >= 2 ?
                    (uint16_t)((((const uint8_t *)[payload bytes])[0] << 8) | ((const uint8_t *)[payload bytes])[1]) : 1005;
                NSString *reason = [payload length] > 2 ? [[[NSString alloc] initWithBytes:
                    (const uint8_t *)[payload bytes] + 2 length:[payload length] - 2
                    encoding:NSUTF8StringEncoding] autorelease] : @"";
                WMLog([NSString stringWithFormat:@"Discord closed the websocket: %u %@", (unsigned)code, reason ? reason : @""]);
                (void)[self _sendFrame:0x8 payload:[payload subdataWithRange:NSMakeRange(0, MIN((NSUInteger)2, [payload length]))]];
                return nil;
            }
            case 0x9: /* ping */
                if (![self _sendFrame:0xA payload:payload]) return nil;
                break;
            default: /* pong and reserved opcodes */
                break;
            }
            continue;
        }
        int ready = WMWaitReadable(_fd, _owner, [_buffer length] ? 0 : seconds);
        if (ready == 0) { if (timedOut) *timedOut = YES; return nil; }
        if (ready < 0) return nil;
        uint8_t chunk[16384];
        ssize_t count = recv(_fd, chunk, sizeof(chunk), 0);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return nil;
        [_buffer appendBytes:chunk length:(NSUInteger)count];
        if ([_buffer length] > WM_RPC_MAX_FRAME + 16) return nil;
    }
}

- (void)interrupt
{
    pthread_mutex_lock(&_mutex);
    if (_fd >= 0) shutdown(_fd, SHUT_RDWR);
    pthread_mutex_unlock(&_mutex);
}

- (void)close
{
    pthread_mutex_lock(&_mutex);
    if (_fd >= 0) { close(_fd); _fd = -1; }
    pthread_mutex_unlock(&_mutex);
}
@end
