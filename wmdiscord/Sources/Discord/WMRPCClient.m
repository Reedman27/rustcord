// SPDX-License-Identifier: GPL-2.0-only
#import "WMRPCClient.h"
#import "WMOAuthStore.h"

#include <errno.h>
#include <string.h>
#include <stdlib.h>
#include <time.h>
#include <sys/time.h>
#include <unistd.h>

/* Rustcord (and arRPC-style servers) answer on discord-ipc-N and the browser
   RPC ports.  Recognise Rustcord by its READY user: with its voice bridge on it
   says so (config.rustcord_voice) and answers the voice commands from the
   Discord web app it runs; otherwise it only implements SET_ACTIVITY and is
   skipped so the real Discord client on another socket is found instead. */
#define WM_RUSTCORD_READY_USER_ID @"1045800378228281345"

typedef enum {
    WMSessionUnavailable = 0, /* not a usable Discord endpoint: try the next one */
    WMSessionEnded,           /* worked, then the connection dropped */
    WMSessionRetry,           /* transient failure (network): back off and retry */
    WMSessionParked           /* authorization declined: wait for the user */
} WMSessionResult;

typedef enum { WMAuthOK = 0, WMAuthRetry, WMAuthDeclined, WMAuthLost } WMAuthResult;

static void WMLog(NSString *message)
{
    const char *text = [message UTF8String];
    fprintf(stderr, "[WMDiscord] %s\n", text ? text : "(message)");
}

static NSString *WMStr(id value)
{
    return ([value isKindOfClass:[NSString class]] && [value length]) ? value : nil;
}

static NSDictionary *WMDict(id value)
{
    return [value isKindOfClass:[NSDictionary class]] ? value : nil;
}

static void *WMWorkerEntry(void *opaque);

@interface WMRPCClient (Worker)
- (void)_run;
- (NSArray *)_endpoints;
- (WMSessionResult)_runSession:(id<WMRPCTransport>)transport;
- (WMAuthResult)_authenticate:(id<WMRPCTransport>)transport;
- (WMAuthResult)_sendAuthenticate:(NSString *)accessToken transport:(id<WMRPCTransport>)transport
                          rejected:(BOOL *)rejected;
- (NSDictionary *)_request:(NSString *)command arguments:(NSDictionary *)arguments
    event:(NSString *)event transport:(id<WMRPCTransport>)transport error:(NSDictionary **)errorData;
- (void)_handleMessage:(NSDictionary *)message;
- (void)_refreshSelectedChannel:(id<WMRPCTransport>)transport;
- (void)_setChannelSubscriptions:(NSString *)channelID transport:(id<WMRPCTransport>)transport;
- (void)_deliverStatus:(NSString *)status;
- (void)_deliverEvent:(NSString *)event data:(NSDictionary *)data;
- (void)_sleep:(double)seconds;
@end

@implementation WMRPCClient

- (id)initWithAuthMode:(WMRPCAuthMode)mode transport:(WMRPCTransportKind)transport
         applicationID:(NSString *)applicationID clientSecret:(NSString *)clientSecret
           redirectURI:(NSString *)redirectURI delegate:(id<WMRPCClientDelegate>)delegate
{
    self = [super init];
    if (self) {
        _authMode = mode;
        _transportKind = transport;
        _applicationID = [(mode == WMRPCAuthStreamKit ? WM_STREAMKIT_CLIENT_ID : applicationID) copy];
        _clientSecret = [clientSecret copy];
        _redirectURI = [redirectURI copy];
        _delegate = delegate;
        pthread_mutex_init(&_mutex, NULL);
        pthread_cond_init(&_wake, NULL);
    }
    return self;
}

- (void)dealloc
{
    [self stop];
    [_applicationID release]; [_clientSecret release]; [_redirectURI release];
    [_subscribedChannelID release];
    pthread_cond_destroy(&_wake);
    pthread_mutex_destroy(&_mutex);
    [super dealloc];
}

- (BOOL)start
{
    if (![_applicationID length]) {
        [self _deliverStatus:@"Set WMDISCORD_CLIENT_ID (or use the default StreamKit mode)"];
        return NO;
    }
    pthread_mutex_lock(&_mutex);
    if (_started) { pthread_mutex_unlock(&_mutex); return YES; }
    _stopping = NO;
    int rc = pthread_create(&_worker, NULL, WMWorkerEntry, self);
    if (rc == 0) _started = YES;
    pthread_mutex_unlock(&_mutex);
    if (rc != 0) WMLog([NSString stringWithFormat:@"pthread_create failed: %s", strerror(rc)]);
    return rc == 0;
}

- (void)stop
{
    pthread_mutex_lock(&_mutex);
    _stopping = YES;
    BOOL shouldJoin = _started;
    pthread_t thread = _worker;
    _started = NO;
    [_transport interrupt];
    pthread_cond_broadcast(&_wake);
    pthread_mutex_unlock(&_mutex);
    if (shouldJoin && !pthread_equal(pthread_self(), thread)) pthread_join(thread, NULL);
}

- (BOOL)isStopping
{
    pthread_mutex_lock(&_mutex);
    BOOL result = _stopping;
    pthread_mutex_unlock(&_mutex);
    return result;
}

- (void)reconnect
{
    pthread_mutex_lock(&_mutex);
    _parked = NO;
    _wakeRequested = YES;
    [_transport interrupt];
    pthread_cond_broadcast(&_wake);
    pthread_mutex_unlock(&_mutex);
}

- (void)forgetAuthorization
{
    [WMOAuthStore deleteTokenForProfile:(_authMode == WMRPCAuthStreamKit ? @"streamkit" : @"app")];
    [self reconnect];
}

/* ---- Delivery (worker -> main thread) ---- */

- (void)_deliverStatus:(NSString *)status
{
    WMLog(status);
    [(NSObject *)_delegate performSelectorOnMainThread:@selector(rpcClientDidChangeStatus:)
        withObject:status waitUntilDone:NO];
}

- (void)_deliverEvent:(NSString *)event data:(NSDictionary *)data
{
    NSDictionary *envelope = [NSDictionary dictionaryWithObjectsAndKeys:
        (event ? event : @""), @"event", (data ? data : [NSDictionary dictionary]), @"data", nil];
    [(NSObject *)_delegate performSelectorOnMainThread:@selector(rpcClientDeliverEvent:)
        withObject:envelope waitUntilDone:NO];
}

/* ---- Worker ---- */

- (void)_sleep:(double)seconds
{
    struct timeval now;
    gettimeofday(&now, NULL);
    double target = (double)now.tv_sec + (double)now.tv_usec / 1e6 + seconds;
    struct timespec deadline;
    deadline.tv_sec = (time_t)target;
    deadline.tv_nsec = (long)((target - (double)deadline.tv_sec) * 1e9);
    pthread_mutex_lock(&_mutex);
    while (!_stopping && !_wakeRequested) {
        if (pthread_cond_timedwait(&_wake, &_mutex, &deadline) == ETIMEDOUT) break;
    }
    _wakeRequested = NO;
    pthread_mutex_unlock(&_mutex);
}

- (NSArray *)_endpoints
{
    NSMutableArray *websockets = [NSMutableArray array];
    NSMutableArray *ipc = [NSMutableArray array];
    BOOL wantWS = _transportKind == WMRPCTransportWebSocket ||
        (_transportKind == WMRPCTransportAuto && _authMode == WMRPCAuthStreamKit);
    BOOL wantIPC = _transportKind == WMRPCTransportIPC || _transportKind == WMRPCTransportAuto;
    if (wantWS) {
        NSString *origin = WM_STREAMKIT_ORIGIN;
        const char *custom = getenv("WMDISCORD_RPC_ORIGIN");
        if (custom && custom[0]) origin = [NSString stringWithUTF8String:custom];
        unsigned short first = 6463;
        const char *portOverride = getenv("WMDISCORD_RPC_PORT");
        if (portOverride && atoi(portOverride) > 0 && atoi(portOverride) < 65526)
            first = (unsigned short)atoi(portOverride);
        for (unsigned short port = first; port < first + 10; port++)
            [websockets addObject:[[[WMWebSocketTransport alloc] initWithPort:port
                clientID:_applicationID origin:origin owner:self] autorelease]];
    }
    if (wantIPC) {
        for (NSString *path in [WMIPCTransport candidatePaths])
            [ipc addObject:[[[WMIPCTransport alloc] initWithPath:path clientID:_applicationID owner:self] autorelease]];
    }
    /* StreamKit is known to work over the websocket; your own app over IPC. */
    NSMutableArray *all = [NSMutableArray array];
    if (_authMode == WMRPCAuthStreamKit) { [all addObjectsFromArray:websockets]; [all addObjectsFromArray:ipc]; }
    else { [all addObjectsFromArray:ipc]; [all addObjectsFromArray:websockets]; }
    return all;
}

- (void)_run
{
    double backoff = 1.0;
    BOOL announcedMissing = NO;
    while (![self isStopping]) {
        NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
        pthread_mutex_lock(&_mutex);
        while (_parked && !_stopping) pthread_cond_wait(&_wake, &_mutex);
        _wakeRequested = NO;
        pthread_mutex_unlock(&_mutex);
        if ([self isStopping]) { [pool drain]; break; }

        WMSessionResult outcome = WMSessionUnavailable;
        for (id<WMRPCTransport> transport in [self _endpoints]) {
            if ([self isStopping]) break;
            outcome = [self _runSession:transport];
            if (outcome != WMSessionUnavailable) break;
        }
        if (outcome == WMSessionUnavailable) {
            if (!announcedMissing) {
                [(NSObject *)_delegate performSelectorOnMainThread:@selector(rpcClientDidDisconnectWithReason:)
                    withObject:@"Discord is not running — waiting for it" waitUntilDone:NO];
                WMLog(@"No Discord RPC endpoint answered (desktop client not running?). Retrying quietly.");
                announcedMissing = YES;
            }
            backoff = MIN(backoff * 2.0, 15.0);
        } else {
            announcedMissing = NO;
            backoff = (outcome == WMSessionEnded) ? 1.0 : MIN(backoff * 2.0, 30.0);
            if (outcome == WMSessionParked) {
                pthread_mutex_lock(&_mutex);
                _parked = YES;
                pthread_mutex_unlock(&_mutex);
            } else if (![self isStopping]) {
                [(NSObject *)_delegate performSelectorOnMainThread:@selector(rpcClientDidDisconnectWithReason:)
                    withObject:@"Discord connection lost — reconnecting" waitUntilDone:NO];
            }
        }
        [pool drain];
        if (![self isStopping] && outcome != WMSessionParked) [self _sleep:backoff];
    }
}

- (WMSessionResult)_runSession:(id<WMRPCTransport>)transport
{
    pthread_mutex_lock(&_mutex);
    if (_stopping) { pthread_mutex_unlock(&_mutex); return WMSessionUnavailable; }
    _transport = [transport retain];
    pthread_mutex_unlock(&_mutex);

    WMSessionResult result = WMSessionUnavailable;
    if ([transport open]) {
        NSDictionary *ready = nil;
        for (int i = 0; i < 20 && !ready && ![self isStopping]; i++) {
            BOOL timedOut = NO;
            NSDictionary *message = [transport readObjectTimeout:5.0 timedOut:&timedOut];
            if (!message) break;
            if ([WMStr([message objectForKey:@"evt"]) isEqualToString:@"READY"]) ready = message;
            else if ([WMStr([message objectForKey:@"evt"]) isEqualToString:@"ERROR"])
                WMLog([NSString stringWithFormat:@"%@ refused the handshake: %@", [transport endpointDescription],
                    [WMDict([message objectForKey:@"data"]) objectForKey:@"message"]]);
        }
        NSDictionary *readyData = WMDict([ready objectForKey:@"data"]);
        NSDictionary *readyUser = WMDict([readyData objectForKey:@"user"]);
        BOOL rustcord = ready && [WMStr([readyUser objectForKey:@"id"]) isEqualToString:WM_RUSTCORD_READY_USER_ID];
        id voiceFlag = [WMDict([readyData objectForKey:@"config"]) objectForKey:@"rustcord_voice"];
        BOOL rustcordVoice = rustcord && [voiceFlag respondsToSelector:@selector(boolValue)] && [voiceFlag boolValue];
        if (rustcord && !rustcordVoice) {
            WMLog([NSString stringWithFormat:@"Skipping %@: that is Rustcord without its voice bridge "
                "(turn on Rustcord's overlay setting to use it).", [transport endpointDescription]]);
        } else if (ready) {
            WMLog([NSString stringWithFormat:@"%@ ready on %@", rustcordVoice ? @"Rustcord voice bridge" : @"Discord RPC",
                [transport endpointDescription]]);
            /* Rustcord's socket lives in your own runtime directory and needs no OAuth. */
            BOOL ignored = NO;
            WMAuthResult auth = rustcordVoice
                ? [self _sendAuthenticate:@"rustcord" transport:transport rejected:&ignored]
                : [self _authenticate:transport];
            if (auth == WMAuthOK) {
                NSArray *global = [NSArray arrayWithObjects:@"VOICE_CHANNEL_SELECT",
                    @"VOICE_SETTINGS_UPDATE", @"VOICE_CONNECTION_STATUS", nil];
                for (NSString *event in global)
                    (void)[self _request:@"SUBSCRIBE" arguments:[NSDictionary dictionary] event:event
                        transport:transport error:NULL];
                NSDictionary *settings = [self _request:@"GET_VOICE_SETTINGS" arguments:[NSDictionary dictionary]
                    event:nil transport:transport error:NULL];
                if (settings) [self _deliverEvent:@"VOICE_SETTINGS_UPDATE" data:settings];
                [self _refreshSelectedChannel:transport];
                while (![self isStopping]) {
                    NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
                    NSDictionary *message = [transport readObjectTimeout:0 timedOut:NULL];
                    if (message) [self _handleMessage:message];
                    BOOL refresh = message && _needsChannelRefresh;
                    if (refresh) { _needsChannelRefresh = NO; [self _refreshSelectedChannel:transport]; }
                    [pool drain];
                    if (!message) break;
                }
                result = WMSessionEnded;
            } else if (auth == WMAuthDeclined) {
                result = WMSessionParked;
            } else if (auth == WMAuthRetry) {
                result = WMSessionRetry;
            } else {
                result = WMSessionEnded;
            }
        }
    }
    [_subscribedChannelID release]; _subscribedChannelID = nil;
    _needsChannelRefresh = NO;
    pthread_mutex_lock(&_mutex);
    [_transport close];
    [_transport release];
    _transport = nil;
    pthread_mutex_unlock(&_mutex);
    if (result == WMSessionEnded)
        [self _deliverEvent:@"VOICE_CHANNEL_DATA" data:[NSDictionary dictionaryWithObject:[NSNull null] forKey:@"channel"]];
    return result;
}

- (NSDictionary *)_request:(NSString *)command arguments:(NSDictionary *)arguments
    event:(NSString *)event transport:(id<WMRPCTransport>)transport error:(NSDictionary **)errorData
{
    if (errorData) *errorData = nil;
    NSString *nonce = [NSString stringWithFormat:@"wmd-%lu-%lu", (unsigned long)getpid(), ++_nonce];
    NSMutableDictionary *request = [NSMutableDictionary dictionaryWithObjectsAndKeys:
        command, @"cmd", nonce, @"nonce", (arguments ? arguments : [NSDictionary dictionary]), @"args", nil];
    if (event) [request setObject:event forKey:@"evt"];
    if (![transport sendObject:request]) return nil;
    while (![self isStopping]) {
        NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
        NSDictionary *message = [transport readObjectTimeout:0 timedOut:NULL];
        if (!message) { [pool drain]; return nil; }
        if ([WMStr([message objectForKey:@"nonce"]) isEqualToString:nonce]) {
            NSDictionary *data = [WMDict([message objectForKey:@"data"]) retain];
            BOOL failed = [WMStr([message objectForKey:@"evt"]) isEqualToString:@"ERROR"];
            [pool drain];
            [data autorelease];
            if (failed) {
                WMLog([NSString stringWithFormat:@"RPC %@%@ failed: %@ %@", command,
                    event ? [NSString stringWithFormat:@" %@", event] : @"",
                    [data objectForKey:@"code"], [data objectForKey:@"message"]]);
                if (errorData) *errorData = data ? data : [NSDictionary dictionary];
                return nil;
            }
            /* A successful command with "data": null still succeeded. */
            return data ? data : [NSDictionary dictionary];
        }
        [self _handleMessage:message];
        [pool drain];
    }
    return nil;
}

- (void)_handleMessage:(NSDictionary *)message
{
    NSString *event = WMStr([message objectForKey:@"evt"]);
    if (![WMStr([message objectForKey:@"cmd"]) isEqualToString:@"DISPATCH"] || !event ||
        [event isEqualToString:@"ERROR"] || [event isEqualToString:@"READY"]) return;
    NSDictionary *data = WMDict([message objectForKey:@"data"]);
    if (!data) data = [NSDictionary dictionary];
    if ([event isEqualToString:@"VOICE_CHANNEL_SELECT"]) _needsChannelRefresh = YES;
    [self _deliverEvent:event data:data];
}

- (WMAuthResult)_sendAuthenticate:(NSString *)accessToken transport:(id<WMRPCTransport>)transport
                          rejected:(BOOL *)rejected
{
    *rejected = NO;
    NSDictionary *error = nil;
    NSDictionary *data = [self _request:@"AUTHENTICATE"
        arguments:[NSDictionary dictionaryWithObject:accessToken forKey:@"access_token"]
        event:nil transport:transport error:&error];
    if (!data) {
        if (error) { *rejected = YES; return WMAuthRetry; }
        return WMAuthLost;
    }
    NSDictionary *user = WMDict([data objectForKey:@"user"]);
    NSArray *scopes = [[data objectForKey:@"scopes"] isKindOfClass:[NSArray class]] ? [data objectForKey:@"scopes"] : nil;
    if (scopes) WMLog([NSString stringWithFormat:@"Authenticated; scopes: %@", [scopes componentsJoinedByString:@", "]]);
    if (_authMode == WMRPCAuthApp && scopes && ![scopes containsObject:@"rpc.voice.read"]) {
        [self _deliverStatus:@"Your app was not granted rpc.voice.read (Discord restricts it). Use StreamKit mode."];
        return WMAuthDeclined;
    }
    if (user)
        [(NSObject *)_delegate performSelectorOnMainThread:@selector(rpcClientDidAuthenticateUser:)
            withObject:user waitUntilDone:NO];
    return WMAuthOK;
}

- (WMAuthResult)_authenticate:(id<WMRPCTransport>)transport
{
    NSString *profile = _authMode == WMRPCAuthStreamKit ? @"streamkit" : @"app";
    NSDictionary *stored = [WMOAuthStore loadTokenForProfile:profile];
    if (stored && _authMode == WMRPCAuthApp) {
        id expiry = [stored objectForKey:@"expires_at"];
        NSString *refresh = WMStr([stored objectForKey:@"refresh_token"]);
        if ([expiry respondsToSelector:@selector(doubleValue)] && [expiry doubleValue] < (double)time(NULL) + 90.0) {
            NSDictionary *renewed = nil;
            if (refresh && [_clientSecret length])
                renewed = [WMOAuthStore refreshToken:refresh clientID:_applicationID clientSecret:_clientSecret error:NULL];
            if (renewed && [WMOAuthStore saveTokenResponse:renewed profile:profile error:NULL]) stored = renewed;
            else { [WMOAuthStore deleteTokenForProfile:profile]; stored = nil; }
        }
    }
    NSString *saved = WMStr([stored objectForKey:@"access_token"]);
    if (saved) {
        [self _deliverStatus:@"Signing in to Discord"];
        BOOL rejected = NO;
        WMAuthResult result = [self _sendAuthenticate:saved transport:transport rejected:&rejected];
        if (!rejected) return result;
        WMLog(@"Saved authorization was rejected; asking Discord again.");
        [WMOAuthStore deleteTokenForProfile:profile];
    }

    NSMutableDictionary *arguments = [NSMutableDictionary dictionaryWithObject:_applicationID forKey:@"client_id"];
    if (_authMode == WMRPCAuthStreamKit) {
        [arguments setObject:[NSArray arrayWithObjects:@"rpc", @"messages.read", @"rpc.notifications.read", nil]
            forKey:@"scopes"];
        [arguments setObject:@"none" forKey:@"prompt"];
    } else {
        if (![_clientSecret length] || ![_redirectURI length]) {
            [self _deliverStatus:@"App mode needs WMDISCORD_CLIENT_SECRET and WMDISCORD_REDIRECT_URI"];
            return WMAuthDeclined;
        }
        [arguments setObject:@"code" forKey:@"response_type"];
        [arguments setObject:[NSArray arrayWithObjects:@"rpc", @"identify", @"rpc.voice.read", nil] forKey:@"scopes"];
    }
    [self _deliverStatus:@"Approve WMDiscord in the Discord window"];
    NSDictionary *error = nil;
    NSDictionary *data = [self _request:@"AUTHORIZE" arguments:arguments event:nil transport:transport error:&error];
    if (!data) {
        if (!error) return WMAuthLost;
        [self _deliverStatus:[NSString stringWithFormat:@"Discord declined: %@ — choose Reconnect to try again",
            WMStr([error objectForKey:@"message"]) ? [error objectForKey:@"message"] : @"authorization failed"]];
        return WMAuthDeclined;
    }
    NSString *code = WMStr([data objectForKey:@"code"]);
    if (!code) {
        [self _deliverStatus:@"Discord did not return an authorization code"];
        return WMAuthDeclined;
    }
    [self _deliverStatus:@"Exchanging authorization"];
    NSError *oauthError = nil;
    NSDictionary *token = _authMode == WMRPCAuthStreamKit ?
        [WMOAuthStore exchangeStreamKitCode:code error:&oauthError] :
        [WMOAuthStore exchangeCode:code clientID:_applicationID clientSecret:_clientSecret
            redirectURI:_redirectURI error:&oauthError];
    if (!token) {
        [self _deliverStatus:[NSString stringWithFormat:@"Token exchange failed: %@ — retrying",
            [oauthError localizedDescription] ? [oauthError localizedDescription] : @"unknown error"]];
        return WMAuthRetry;
    }
    if (![WMOAuthStore saveTokenResponse:token profile:profile error:&oauthError])
        WMLog([NSString stringWithFormat:@"Could not save the token (%@); you will be asked again next time.",
            [oauthError localizedDescription]]);
    BOOL rejected = NO;
    WMAuthResult result = [self _sendAuthenticate:WMStr([token objectForKey:@"access_token"]) transport:transport
        rejected:&rejected];
    return rejected ? WMAuthRetry : result;
}

- (void)_setChannelSubscriptions:(NSString *)channelID transport:(id<WMRPCTransport>)transport
{
    if ((channelID == _subscribedChannelID) || [channelID isEqualToString:_subscribedChannelID]) return;
    NSArray *events = [NSArray arrayWithObjects:@"VOICE_STATE_CREATE", @"VOICE_STATE_UPDATE",
        @"VOICE_STATE_DELETE", @"SPEAKING_START", @"SPEAKING_STOP", nil];
    if (_subscribedChannelID) {
        NSDictionary *arguments = [NSDictionary dictionaryWithObject:_subscribedChannelID forKey:@"channel_id"];
        for (NSString *name in events)
            (void)[self _request:@"UNSUBSCRIBE" arguments:arguments event:name transport:transport error:NULL];
    }
    [_subscribedChannelID release];
    _subscribedChannelID = [channelID copy];
    if (_subscribedChannelID) {
        NSDictionary *arguments = [NSDictionary dictionaryWithObject:_subscribedChannelID forKey:@"channel_id"];
        for (NSString *name in events)
            (void)[self _request:@"SUBSCRIBE" arguments:arguments event:name transport:transport error:NULL];
    }
}

- (void)_refreshSelectedChannel:(id<WMRPCTransport>)transport
{
    NSDictionary *error = nil;
    NSDictionary *channel = [self _request:@"GET_SELECTED_VOICE_CHANNEL" arguments:[NSDictionary dictionary]
        event:nil transport:transport error:&error];
    if (!channel && error) {
        [self _deliverStatus:@"Connected, but Discord refused to share voice data"];
        return;
    }
    NSString *channelID = WMStr([channel objectForKey:@"id"]);
    if (!channelID) {
        [self _setChannelSubscriptions:nil transport:transport];
        [self _deliverEvent:@"VOICE_CHANNEL_DATA" data:[NSDictionary dictionaryWithObject:[NSNull null] forKey:@"channel"]];
        [self _deliverStatus:@"Connected — not in a voice channel"];
        return;
    }
    id states = [channel objectForKey:@"voice_states"];
    WMLog([NSString stringWithFormat:@"Voice channel %@ with %lu member(s)", channelID,
        (unsigned long)([states isKindOfClass:[NSArray class]] ? [states count] : 0)]);
    /* Roster first, then subscribe: events the subscriptions bring in at once (who is
       already speaking) must find the members, or the model drops them. */
    [self _deliverEvent:@"VOICE_CHANNEL_DATA" data:[NSDictionary dictionaryWithObject:channel forKey:@"channel"]];
    [self _setChannelSubscriptions:channelID transport:transport];
    NSString *name = WMStr([channel objectForKey:@"name"]);
    [self _deliverStatus:[NSString stringWithFormat:@"Connected — %@", name ? name : @"voice channel"]];
}
@end

static void *WMWorkerEntry(void *opaque)
{
    NSAutoreleasePool *pool = [[NSAutoreleasePool alloc] init];
    [(WMRPCClient *)opaque _run];
    [pool drain];
    return NULL;
}
