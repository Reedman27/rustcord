// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_VOICE_MODEL_H
#define WM_VOICE_MODEL_H

#import <Foundation/Foundation.h>

/* Channel and participant state, independent of AppKit.  Snapshots are
   dictionaries with keys id, name, avatar, speaking, muted, deafened, bot, self. */
@interface WMVoiceModel : NSObject
{
    NSMutableDictionary *_participants;
    NSString *_channelName;
    NSString *_channelID;
    NSString *_status;
    NSString *_selfUserID;
    BOOL _selfMuted;
    BOOL _selfDeafened;
}
- (void)reset;
- (void)setStatus:(NSString *)status;
- (NSString *)status;
- (NSString *)channelName;
- (NSString *)channelID;
- (BOOL)isInVoice;
- (void)setChannelName:(NSString *)name channelID:(NSString *)channelID;
- (void)setSelfUserID:(NSString *)userID;
- (NSString *)selfUserID;
- (BOOL)isSelfMuted;
- (BOOL)isSelfDeafened;
- (NSUInteger)participantCount;
- (NSUInteger)speakingCount;
- (BOOL)isSelfSpeaking;
- (NSArray *)participantSnapshots;
- (void)applyChannelSnapshot:(NSDictionary *)channel;
- (void)applyEvent:(NSString *)event data:(NSDictionary *)data;
@end

#endif
