// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_RPC_CLIENT_H
#define WM_RPC_CLIENT_H

#import <Foundation/Foundation.h>
#include <pthread.h>
#import "WMRPCTransport.h"

/* Discord's StreamKit application, which Discord has approved for voice RPC.
   Its public token exchange needs no client secret. */
#define WM_STREAMKIT_CLIENT_ID @"207646673902501888"
#define WM_STREAMKIT_ORIGIN @"http://localhost:3000"

@protocol WMRPCClientDelegate <NSObject>
/* All delivered on the main thread. */
- (void)rpcClientDidChangeStatus:(NSString *)status;
- (void)rpcClientDidAuthenticateUser:(NSDictionary *)user;
- (void)rpcClientDidDisconnectWithReason:(NSString *)reason;
- (void)rpcClientDeliverEvent:(NSDictionary *)envelope;
@end

typedef enum {
    WMRPCAuthStreamKit = 0, /* default: no Developer Portal app needed */
    WMRPCAuthApp            /* your own application: client ID + secret + redirect */
} WMRPCAuthMode;

typedef enum {
    WMRPCTransportAuto = 0,
    WMRPCTransportIPC,
    WMRPCTransportWebSocket
} WMRPCTransportKind;

/* All socket work runs on one joinable POSIX worker. */
@interface WMRPCClient : NSObject <WMStopping>
{
@private
    id<WMRPCClientDelegate> _delegate; /* assign; the app delegate owns the client */
    WMRPCAuthMode _authMode;
    WMRPCTransportKind _transportKind;
    NSString *_applicationID;
    NSString *_clientSecret;
    NSString *_redirectURI;
    NSString *_subscribedChannelID;
    id<WMRPCTransport> _transport; /* guarded by _mutex */
    pthread_t _worker;
    pthread_mutex_t _mutex;
    pthread_cond_t _wake;
    BOOL _started;
    BOOL _stopping;
    BOOL _parked;         /* authorization declined: wait for -reconnect */
    BOOL _wakeRequested;
    BOOL _needsChannelRefresh;
    unsigned long _nonce;
}
- (id)initWithAuthMode:(WMRPCAuthMode)mode
             transport:(WMRPCTransportKind)transport
         applicationID:(NSString *)applicationID
          clientSecret:(NSString *)clientSecret
           redirectURI:(NSString *)redirectURI
              delegate:(id<WMRPCClientDelegate>)delegate;
- (BOOL)start;
- (void)stop;
- (BOOL)isStopping;
/* Drop the connection and try again now (also after a declined prompt). */
- (void)reconnect;
/* Delete saved tokens, then reconnect (Discord asks for approval again). */
- (void)forgetAuthorization;
@end

#endif
