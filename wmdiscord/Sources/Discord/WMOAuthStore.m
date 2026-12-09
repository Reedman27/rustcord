// SPDX-License-Identifier: GPL-2.0-only
#import "WMOAuthStore.h"
#import "../Utilities/WMCurlRuntime.h"
#import <curl/curl.h>
#include <sys/stat.h>
#include <errno.h>
#include <string.h>
#include <stdlib.h>
#include <time.h>
#include <pthread.h>
#include <fcntl.h>
#include <unistd.h>

static size_t WMCurlWrite(char *bytes, size_t size, size_t count, void *context)
{
    size_t length = size * count;
    NSMutableData *data = (NSMutableData *)context;
    [data appendBytes:bytes length:length];
    return length;
}

static NSString *WMFormEscape(CURL *curl, NSString *value)
{
    const char *utf8 = [value UTF8String];
    char *escaped = curl_easy_escape(curl, utf8 ? utf8 : "", 0);
    if (!escaped) return @"";
    NSString *result = [NSString stringWithUTF8String:escaped];
    curl_free(escaped);
    return result;
}

static NSString *WMFormBody(CURL *curl, NSDictionary *fields)
{
    NSMutableArray *parts = [NSMutableArray array];
    for (NSString *key in fields) {
        id raw = [fields objectForKey:key];
        NSString *value = [raw isKindOfClass:[NSString class]] ? raw : [raw description];
        [parts addObject:[NSString stringWithFormat:@"%@=%@", WMFormEscape(curl, key), WMFormEscape(curl, value)]];
    }
    return [parts componentsJoinedByString:@"&"];
}

@implementation WMOAuthStore

static NSError *WMOAuthError(NSInteger code, NSString *description)
{
    return [NSError errorWithDomain:@"WMOAuthStore" code:code
        userInfo:[NSDictionary dictionaryWithObject:description forKey:NSLocalizedDescriptionKey]];
}

+ (NSString *)_directory
{
    const char *xdg = getenv("XDG_CONFIG_HOME");
    NSString *base = (xdg && xdg[0]) ? [NSString stringWithUTF8String:xdg] :
        [NSHomeDirectory() stringByAppendingPathComponent:@".config"];
    return [base stringByAppendingPathComponent:@"wmdiscord"];
}

+ (NSString *)tokenPathForProfile:(NSString *)profile
{
    NSString *name = [profile isEqualToString:@"streamkit"] ? @"token-streamkit.json" : @"token.json";
    return [[self _directory] stringByAppendingPathComponent:name];
}

+ (NSDictionary *)loadTokenForProfile:(NSString *)profile
{
    NSString *path = [self tokenPathForProfile:profile];
    NSData *data = [NSData dataWithContentsOfFile:path];
    if (!data) return nil;
    (void)chmod([path fileSystemRepresentation], 0600);
    id value = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    return [value isKindOfClass:[NSDictionary class]] ? value : nil;
}

+ (NSDictionary *)_post:(NSString *)url body:(NSData *)body contentType:(NSString *)contentType
                  error:(NSError **)error
{
    WMInitializeCurlRuntime();
    CURL *curl = curl_easy_init();
    if (!curl) {
        if (error) *error = WMOAuthError(1, @"Could not initialize libcurl");
        return nil;
    }
    NSMutableData *response = [NSMutableData data];
    char curlError[CURL_ERROR_SIZE];
    memset(curlError, 0, sizeof(curlError));
    NSString *header = [NSString stringWithFormat:@"Content-Type: %@", contentType];
    curl_easy_setopt(curl, CURLOPT_URL, [url UTF8String]);
    curl_easy_setopt(curl, CURLOPT_POST, 1L);
    curl_easy_setopt(curl, CURLOPT_POSTFIELDS, [body bytes]);
    curl_easy_setopt(curl, CURLOPT_POSTFIELDSIZE, (long)[body length]);
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, WMCurlWrite);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, response);
    curl_easy_setopt(curl, CURLOPT_ERRORBUFFER, curlError);
    curl_easy_setopt(curl, CURLOPT_CONNECTTIMEOUT, 15L);
    curl_easy_setopt(curl, CURLOPT_TIMEOUT, 30L);
    curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L);
    curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 1L);
    curl_easy_setopt(curl, CURLOPT_SSL_VERIFYHOST, 2L);
    curl_easy_setopt(curl, CURLOPT_USERAGENT, "WMDiscord/0.4.0 (GNUstep; X11)");
    struct curl_slist *headers = curl_slist_append(NULL, [header UTF8String]);
    curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);

    CURLcode result = curl_easy_perform(curl);
    long status = 0;
    curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
    curl_slist_free_all(headers);
    curl_easy_cleanup(curl);

    if (result != CURLE_OK || status < 200 || status >= 300) {
        NSString *description = (result != CURLE_OK) ?
            [NSString stringWithUTF8String:(curlError[0] ? curlError : curl_easy_strerror(result))] :
            [NSString stringWithFormat:@"%@ returned HTTP %ld", url, status];
        if (error) *error = WMOAuthError((NSInteger)status, description);
        return nil;
    }
    id parsed = [NSJSONSerialization JSONObjectWithData:response options:0 error:error];
    if (![parsed isKindOfClass:[NSDictionary class]]) {
        if (error && !*error) *error = WMOAuthError(2, @"Token endpoint did not return a JSON object");
        return nil;
    }
    return parsed;
}

+ (NSDictionary *)_postFields:(NSDictionary *)fields error:(NSError **)error
{
    WMInitializeCurlRuntime();
    CURL *curl = curl_easy_init();
    if (!curl) {
        if (error) *error = WMOAuthError(1, @"Could not initialize libcurl");
        return nil;
    }
    NSString *body = WMFormBody(curl, fields);
    curl_easy_cleanup(curl);
    return [self _post:@"https://discord.com/api/oauth2/token"
        body:[body dataUsingEncoding:NSUTF8StringEncoding]
        contentType:@"application/x-www-form-urlencoded" error:error];
}

+ (NSDictionary *)exchangeCode:(NSString *)code clientID:(NSString *)clientID
                  clientSecret:(NSString *)clientSecret redirectURI:(NSString *)redirectURI
                         error:(NSError **)error
{
    if (![code length] || ![clientID length] || ![clientSecret length] || ![redirectURI length]) {
        if (error) *error = WMOAuthError(3, @"Missing code, client ID, client secret or redirect URI");
        return nil;
    }
    /* The redirect is deliberately used here, not in the native IPC AUTHORIZE frame. */
    NSDictionary *fields = [NSDictionary dictionaryWithObjectsAndKeys:
        clientID, @"client_id", clientSecret, @"client_secret",
        @"authorization_code", @"grant_type", code, @"code", redirectURI, @"redirect_uri", nil];
    return [self _postFields:fields error:error];
}

+ (NSDictionary *)refreshToken:(NSString *)refreshToken clientID:(NSString *)clientID
                  clientSecret:(NSString *)clientSecret error:(NSError **)error
{
    if (![refreshToken length] || ![clientID length] || ![clientSecret length]) return nil;
    NSDictionary *fields = [NSDictionary dictionaryWithObjectsAndKeys:
        clientID, @"client_id", clientSecret, @"client_secret",
        @"refresh_token", @"grant_type", refreshToken, @"refresh_token", nil];
    return [self _postFields:fields error:error];
}

+ (NSString *)streamKitTokenURL
{
    /* Overridable for the end-to-end test; only https or loopback http. */
    const char *override = getenv("WMDISCORD_STREAMKIT_TOKEN_URL");
    if (override && override[0]) {
        NSString *url = [NSString stringWithUTF8String:override];
        if ([url hasPrefix:@"https://"] || [url hasPrefix:@"http://127.0.0.1:"] ||
            [url hasPrefix:@"http://localhost:"]) return url;
        NSLog(@"[WMDiscord] Ignoring WMDISCORD_STREAMKIT_TOKEN_URL: only https:// or loopback http is allowed.");
    }
    return @"https://streamkit.discord.com/overlay/token";
}

+ (NSDictionary *)exchangeStreamKitCode:(NSString *)code error:(NSError **)error
{
    if (![code length]) {
        if (error) *error = WMOAuthError(3, @"Missing authorization code");
        return nil;
    }
    NSData *body = [NSJSONSerialization dataWithJSONObject:
        [NSDictionary dictionaryWithObject:code forKey:@"code"] options:0 error:error];
    if (!body) return nil;
    NSDictionary *reply = [self _post:[self streamKitTokenURL] body:body
        contentType:@"application/json" error:error];
    if (reply && ![[reply objectForKey:@"access_token"] isKindOfClass:[NSString class]]) {
        if (error) *error = WMOAuthError(4, @"StreamKit did not return an access token");
        return nil;
    }
    return reply;
}

+ (BOOL)saveTokenResponse:(NSDictionary *)response profile:(NSString *)profile error:(NSError **)error
{
    NSString *access = [response objectForKey:@"access_token"];
    if (![access isKindOfClass:[NSString class]] || [access length] == 0) return NO;
    NSMutableDictionary *saved = [NSMutableDictionary dictionaryWithDictionary:response];
    id expires = [response objectForKey:@"expires_in"];
    if ([expires respondsToSelector:@selector(doubleValue)])
        [saved setObject:[NSNumber numberWithDouble:time(NULL) + [expires doubleValue]] forKey:@"expires_at"];
    NSString *path = [self tokenPathForProfile:profile];
    NSString *directory = [path stringByDeletingLastPathComponent];
    NSDictionary *attributes = [NSDictionary dictionaryWithObject:[NSNumber numberWithUnsignedShort:0700]
        forKey:NSFilePosixPermissions];
    if (![[NSFileManager defaultManager] createDirectoryAtPath:directory
        withIntermediateDirectories:YES attributes:attributes error:error]) return NO;
    (void)chmod([directory fileSystemRepresentation], 0700);
    NSData *data = [NSJSONSerialization dataWithJSONObject:saved options:NSJSONWritingPrettyPrinted error:error];
    if (!data) return NO;
    /* Create the file 0600 before any token bytes are written. */
    NSString *temporary = [path stringByAppendingString:@".tmp"];
    int fd = open([temporary fileSystemRepresentation], O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) {
        if (error) *error = [NSError errorWithDomain:NSPOSIXErrorDomain code:errno userInfo:nil];
        return NO;
    }
    const uint8_t *bytes = [data bytes];
    size_t written = 0;
    BOOL ok = YES;
    while (written < [data length]) {
        ssize_t count = write(fd, bytes + written, [data length] - written);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) { ok = NO; break; }
        written += (size_t)count;
    }
    if (ok && fsync(fd) != 0) ok = NO;
    close(fd);
    if (ok && rename([temporary fileSystemRepresentation], [path fileSystemRepresentation]) != 0) ok = NO;
    if (!ok) {
        unlink([temporary fileSystemRepresentation]);
        if (error) *error = [NSError errorWithDomain:NSPOSIXErrorDomain code:errno userInfo:nil];
    }
    return ok;
}

+ (void)deleteTokenForProfile:(NSString *)profile
{
    [[NSFileManager defaultManager] removeItemAtPath:[self tokenPathForProfile:profile] error:NULL];
}

+ (void)deleteAllTokens
{
    [self deleteTokenForProfile:@"streamkit"];
    [self deleteTokenForProfile:@"app"];
}
@end
