// SPDX-License-Identifier: GPL-2.0-only
#import "WMVoiceModel.h"
#import "WMParticipant.h"

static NSInteger WMCompareSnapshots(id left, id right, void *context)
{
    (void)context;
    NSString *a = [left objectForKey:@"name"];
    NSString *b = [right objectForKey:@"name"];
    NSComparisonResult result = [a localizedCaseInsensitiveCompare:b];
    if (result == NSOrderedSame)
        result = [[left objectForKey:@"id"] compare:[right objectForKey:@"id"]];
    return (NSInteger)result;
}

static NSString *WMString(id value)
{
    return ([value isKindOfClass:[NSString class]] && [value length]) ? value : nil;
}

@implementation WMVoiceModel
- (id)init
{
    self = [super init];
    if (self) {
        _participants = [[NSMutableDictionary alloc] init];
        _channelName = [@"" copy];
        _channelID = [@"" copy];
        _status = [@"Waiting for Discord" copy];
    }
    return self;
}
- (void)dealloc
{
    [_participants release]; [_channelName release]; [_channelID release]; [_status release];
    [_selfUserID release];
    [super dealloc];
}
- (void)reset
{
    [_participants removeAllObjects];
    [self setChannelName:@"" channelID:@""];
    _selfMuted = NO; _selfDeafened = NO;
}
- (void)setStatus:(NSString *)status
{
    NSString *next = WMString(status) ? status : @"";
    if (_status != next) { [_status release]; _status = [next copy]; }
}
- (NSString *)status { return _status; }
- (NSString *)channelName { return _channelName; }
- (NSString *)channelID { return _channelID; }
- (BOOL)isInVoice { return [_channelID length] > 0; }
- (void)setChannelName:(NSString *)name channelID:(NSString *)channelID
{
    NSString *safeName = [name isKindOfClass:[NSString class]] ? name : @"";
    NSString *safeID = [channelID isKindOfClass:[NSString class]] ? channelID : @"";
    if (![safeID isEqualToString:_channelID]) [_participants removeAllObjects];
    if (_channelName != safeName) { [_channelName release]; _channelName = [safeName copy]; }
    if (_channelID != safeID) { [_channelID release]; _channelID = [safeID copy]; }
}
- (void)setSelfUserID:(NSString *)userID
{
    NSString *next = WMString(userID);
    if (_selfUserID != next) { [_selfUserID release]; _selfUserID = [next copy]; }
}
- (NSString *)selfUserID { return _selfUserID; }
- (BOOL)isSelfMuted { return _selfMuted; }
- (BOOL)isSelfDeafened { return _selfDeafened; }
- (NSUInteger)participantCount { return [_participants count]; }
- (NSUInteger)speakingCount
{
    NSUInteger count = 0;
    for (WMParticipant *participant in [_participants allValues])
        if ([participant isSpeaking]) count++;
    return count;
}
- (BOOL)isSelfSpeaking
{
    return _selfUserID ? [[_participants objectForKey:_selfUserID] isSpeaking] : NO;
}

- (NSArray *)participantSnapshots
{
    NSMutableArray *result = [NSMutableArray arrayWithCapacity:[_participants count]];
    for (WMParticipant *participant in [_participants allValues]) {
        NSMutableDictionary *snapshot = [NSMutableDictionary dictionaryWithDictionary:
            [participant dictionaryRepresentation]];
        BOOL isSelf = _selfUserID && [[participant userID] isEqualToString:_selfUserID];
        [snapshot setObject:[NSNumber numberWithBool:isSelf] forKey:@"self"];
        if (isSelf) {
            /* The local client knows its own mute/deaf state best. */
            if (_selfMuted) [snapshot setObject:[NSNumber numberWithBool:YES] forKey:@"muted"];
            if (_selfDeafened) [snapshot setObject:[NSNumber numberWithBool:YES] forKey:@"deafened"];
        }
        [result addObject:snapshot];
    }
    [result sortUsingFunction:WMCompareSnapshots context:NULL];
    return result;
}

- (NSString *)_userIDFromPayload:(NSDictionary *)data
{
    NSString *uid = WMString([data objectForKey:@"user_id"]);
    NSDictionary *user = [data objectForKey:@"user"];
    if (!uid && [user isKindOfClass:[NSDictionary class]]) uid = WMString([user objectForKey:@"id"]);
    return uid;
}

- (WMParticipant *)_participantForID:(NSString *)uid create:(BOOL)create
{
    if (!WMString(uid)) return nil;
    WMParticipant *participant = [_participants objectForKey:uid];
    if (!participant && create) {
        participant = [[[WMParticipant alloc] initWithUserID:uid] autorelease];
        [_participants setObject:participant forKey:uid];
    }
    return participant;
}

- (void)applyChannelSnapshot:(NSDictionary *)channel
{
    if (![channel isKindOfClass:[NSDictionary class]]) {
        [self setChannelName:@"" channelID:@""];
        return;
    }
    NSString *channelID = WMString([channel objectForKey:@"id"]);
    if (!channelID) {
        [self setChannelName:@"" channelID:@""];
        return;
    }
    NSString *name = WMString([channel objectForKey:@"name"]);
    [self setChannelName:(name ? name : @"Voice channel") channelID:channelID];
    NSArray *states = [channel objectForKey:@"voice_states"];
    if ([states isKindOfClass:[NSArray class]]) {
        /* Rebuild the roster but keep the speaking flag of people who stay. */
        NSMutableSet *speaking = [NSMutableSet set];
        for (WMParticipant *participant in [_participants allValues])
            if ([participant isSpeaking]) [speaking addObject:[participant userID]];
        [_participants removeAllObjects];
        for (NSDictionary *state in states) {
            if (![state isKindOfClass:[NSDictionary class]]) continue;
            NSString *uid = [self _userIDFromPayload:state];
            WMParticipant *participant = [self _participantForID:uid create:YES];
            [participant applyVoicePayload:state];
            if ([speaking containsObject:uid]) [participant setSpeaking:YES];
        }
    }
}

- (void)applyEvent:(NSString *)event data:(NSDictionary *)data
{
    if (![event isKindOfClass:[NSString class]] || ![data isKindOfClass:[NSDictionary class]]) return;
    if ([event isEqualToString:@"VOICE_STATE_CREATE"] || [event isEqualToString:@"VOICE_STATE_UPDATE"]) {
        NSString *uid = [self _userIDFromPayload:data];
        WMParticipant *participant = [self _participantForID:uid create:YES];
        [participant applyVoicePayload:data];
    } else if ([event isEqualToString:@"VOICE_STATE_DELETE"]) {
        NSString *uid = [self _userIDFromPayload:data];
        if (uid) [_participants removeObjectForKey:uid];
    } else if ([event isEqualToString:@"SPEAKING_START"] || [event isEqualToString:@"SPEAKING_STOP"]) {
        /* Never invent a "Discord user" row for someone we have no voice state for. */
        WMParticipant *participant = [self _participantForID:[self _userIDFromPayload:data] create:NO];
        [participant setSpeaking:[event isEqualToString:@"SPEAKING_START"]];
    } else if ([event isEqualToString:@"VOICE_SETTINGS_UPDATE"]) {
        id mute = [data objectForKey:@"mute"];
        id deaf = [data objectForKey:@"deaf"];
        if ([mute respondsToSelector:@selector(boolValue)]) _selfMuted = [mute boolValue];
        if ([deaf respondsToSelector:@selector(boolValue)]) _selfDeafened = [deaf boolValue];
    } else if ([event isEqualToString:@"VOICE_CHANNEL_SELECT"]) {
        if (!WMString([data objectForKey:@"channel_id"])) [self setChannelName:@"" channelID:@""];
    }
}
@end
