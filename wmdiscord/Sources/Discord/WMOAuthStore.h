// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_OAUTH_STORE_H
#define WM_OAUTH_STORE_H

#import <Foundation/Foundation.h>

/* Stores only OAuth tokens (mode 0600 under $XDG_CONFIG_HOME/wmdiscord), never
   an application client secret.  Each auth profile has its own file:
   "streamkit" -> token-streamkit.json, "app" -> token.json. */
@interface WMOAuthStore : NSObject
+ (NSString *)tokenPathForProfile:(NSString *)profile;
+ (NSDictionary *)loadTokenForProfile:(NSString *)profile;
+ (BOOL)saveTokenResponse:(NSDictionary *)response profile:(NSString *)profile error:(NSError **)error;
+ (void)deleteTokenForProfile:(NSString *)profile;
+ (void)deleteAllTokens;

/* Your own Developer Portal application (needs its client secret). */
+ (NSDictionary *)exchangeCode:(NSString *)code
                      clientID:(NSString *)clientID
                  clientSecret:(NSString *)clientSecret
                   redirectURI:(NSString *)redirectURI
                         error:(NSError **)error;
+ (NSDictionary *)refreshToken:(NSString *)refreshToken
                      clientID:(NSString *)clientID
                  clientSecret:(NSString *)clientSecret
                         error:(NSError **)error;

/* Discord StreamKit's public exchange: POST {"code": ...} as JSON. */
+ (NSDictionary *)exchangeStreamKitCode:(NSString *)code error:(NSError **)error;
+ (NSString *)streamKitTokenURL;
@end

#endif
