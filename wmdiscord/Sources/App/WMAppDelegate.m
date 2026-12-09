// SPDX-License-Identifier: GPL-2.0-only
#import "WMAppDelegate.h"
#import "../Platform/WMX11.h"
#import "../Overlay/WMDrawing.h"
#include <signal.h>
#include <stdlib.h>
#include <unistd.h>

NSDictionary *WMCommandLineOptions = nil;
extern NSString *WMPIDFilePath;

static volatile sig_atomic_t gToggleOverlay = 0, gTogglePanel = 0, gReconnect = 0, gQuit = 0;
static void WMSignalHandler(int number)
{
    if (number == SIGUSR1) gToggleOverlay = 1;
    else if (number == SIGUSR2) gTogglePanel = 1;
    else if (number == SIGHUP) gReconnect = 1;
    else gQuit = 1;
}

static NSString *const kOverlayMode = @"WMDiscordOverlayMode";
static NSString *const kOverlayCorner = @"WMDiscordOverlayCorner";
static NSString *const kOnlySpeaking = @"WMDiscordOverlayOnlySpeaking";
static NSString *const kMaxRows = @"WMDiscordOverlayMaxRows";
static NSString *const kClickThrough = @"WMDiscordClickThrough";
static NSString *const kPanelVisible = @"WMDiscordPanelVisible";
static NSString *const kPanelFloating = @"WMDiscordPanelFloating";
static NSString *const kGameClasses = @"WMDiscordGameClasses";
static NSString *const kIgnoreClasses = @"WMDiscordIgnoreClasses";
static NSString *const kFullscreenIsGame = @"WMDiscordFullscreenIsGame";
static NSString *const kHotkeyOverlay = @"WMDiscordHotkeyOverlay";
static NSString *const kHotkeyClickThrough = @"WMDiscordHotkeyClickThrough";
static NSString *const kHotkeyPanel = @"WMDiscordHotkeyPanel";
static NSString *const kAuth = @"WMDiscordAuth";
static NSString *const kTransport = @"WMDiscordTransport";

static NSString *WMOption(NSString *name)
{
    id value = [WMCommandLineOptions objectForKey:name];
    return [value isKindOfClass:[NSString class]] ? value : nil;
}

static NSString *WMEnv(const char *name)
{
    const char *value = getenv(name);
    return (value && value[0]) ? [NSString stringWithUTF8String:value] : nil;
}

static void WMConfigureUnicodeFontFallback(void)
{
    /* NSFont +fontWithName:size: expects PostScript names.  Fontconfig/Cairo
       does per-glyph fallback inside one font only, so a broad preferred list
       is the best GNUstep can do for CJK, Arabic, symbols. */
    NSArray *preferred = [NSArray arrayWithObjects:
        @"NotoSans-Regular", @"NotoSansCJKjp-Regular", @"NotoSansCJK-Regular", @"NotoSansArabic-Regular",
        @"NotoSansHebrew-Regular", @"NotoSansDevanagari-Regular", @"NotoSansSymbols2-Regular",
        @"NotoSansSymbols-Regular", @"DejaVuSans", @"FreeSans", @"LiberationSans", nil];
    NSMutableArray *fallbacks = [NSMutableArray arrayWithArray:preferred];
    for (NSString *fontName in [NSFont preferredFontNames])
        if ([fontName isKindOfClass:[NSString class]] && ![fallbacks containsObject:fontName])
            [fallbacks addObject:fontName];
    [NSFont setPreferredFontNames:fallbacks];
}

@interface WMAppDelegate ()
- (void)_createPanel;
- (void)_createOverlay;
- (void)_createAppIcon;
- (void)_installMenu;
- (void)_startWatcher;
- (void)_startDiscord;
- (void)_startDemo;
- (void)_refresh;
- (void)_updateOverlay;
- (void)_applyPanelFloating;
- (void)_checkControl:(NSTimer *)timer;
- (void)_tickDemo:(NSTimer *)timer;
- (void)_setPanelVisible:(BOOL)visible;
@end

@implementation WMAppDelegate

/* ---- Launch ---- */

- (void)applicationWillFinishLaunching:(NSNotification *)notification
{
    (void)notification;
    NSUserDefaults *defaults = [NSUserDefaults standardUserDefaults];
    [defaults registerDefaults:[NSDictionary dictionaryWithObjectsAndKeys:
        @"auto", kOverlayMode, @"top-left", kOverlayCorner,
        [NSNumber numberWithBool:NO], kOnlySpeaking, [NSNumber numberWithInt:8], kMaxRows,
        [NSNumber numberWithBool:NO], kClickThrough, [NSNumber numberWithBool:YES], kPanelVisible,
        [NSNumber numberWithBool:YES], kPanelFloating, [NSNumber numberWithBool:YES], kFullscreenIsGame,
        [NSArray array], kGameClasses, [NSArray array], kIgnoreClasses,
        @"ctrl+alt+i", kHotkeyOverlay, @"ctrl+alt+o", kHotkeyClickThrough, @"ctrl+alt+p", kHotkeyPanel,
        @"streamkit", kAuth, @"auto", kTransport, nil]];
    /* The app icon must be set before the GNUstep appicon window appears. */
    [NSApp setApplicationIconImage:WMApplicationIconImage()];
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification
{
    (void)notification;
    WMX11InstallErrorHandler();
    WMConfigureUnicodeFontFallback();
    NSUserDefaults *defaults = [NSUserDefaults standardUserDefaults];
    _demoMode = [WMCommandLineOptions objectForKey:@"demo"] != nil;
    _hideUntilVoice = [WMCommandLineOptions objectForKey:@"hide-until-voice"] != nil;
    if ([WMCommandLineOptions objectForKey:@"reset"]) {
        [defaults removeObjectForKey:kClickThrough];
        [defaults removeObjectForKey:kPanelVisible];
        [defaults removeObjectForKey:@"NSWindow Frame WMDiscordPanel"];
    }
    _overlayMode = [(WMOption(@"overlay") ?: [defaults stringForKey:kOverlayMode]) copy];
    if (![[NSArray arrayWithObjects:@"auto", @"always", @"never", nil] containsObject:_overlayMode]) {
        [_overlayMode release]; _overlayMode = [@"auto" copy];
    }
    _overlayCorner = [(WMOption(@"corner") ?: [defaults stringForKey:kOverlayCorner]) copy];
    _onlySpeaking = [WMCommandLineOptions objectForKey:@"only-speaking"] ? YES : [defaults boolForKey:kOnlySpeaking];
    _overlayMaxRows = (NSUInteger)MAX(1, MIN(30, [defaults integerForKey:kMaxRows]));
    _clickThrough = [defaults boolForKey:kClickThrough];
    _panelFloating = [defaults boolForKey:kPanelFloating];

    _voiceModel = [[WMVoiceModel alloc] init];
    _avatarCache = [[WMAvatarCache alloc] initWithDelegate:self];
    [self _createPanel];
    [self _createOverlay];
    [self _createAppIcon];
    [self _installMenu];

    BOOL showPanel = [defaults boolForKey:kPanelVisible] && ![WMCommandLineOptions objectForKey:@"hide-panel"] &&
        !_hideUntilVoice;
    if (showPanel) [self _setPanelVisible:YES];
    [self _startWatcher];
    NSLog(@"[WMDiscord] X11 windows: panel 0x%lx, overlay 0x%lx%@.",
        (unsigned long)WMX11WindowForNSWindow(_panel), (unsigned long)WMX11WindowForNSWindow(_overlay),
        WMX11HasShapeExtension() ? @"" : @" (no X Shape extension: overlay is rectangular, no click-through)");

    signal(SIGUSR1, WMSignalHandler);
    signal(SIGUSR2, WMSignalHandler);
    signal(SIGHUP, WMSignalHandler);
    signal(SIGTERM, WMSignalHandler);
    signal(SIGINT, WMSignalHandler);
    _controlTimer = [[NSTimer scheduledTimerWithTimeInterval:0.25 target:self
        selector:@selector(_checkControl:) userInfo:nil repeats:YES] retain];

    if (_demoMode) [self _startDemo];
    else [self _startDiscord];
    [self _refresh];
}

- (void)_createPanel
{
    NSUInteger rows = 6;
    NSRect visible = [[NSScreen mainScreen] visibleFrame];
    CGFloat width = 300.0, height = [WMPanelView contentHeightForRows:rows];
    NSRect frame = NSMakeRect(NSMaxX(visible) - width - 30.0, NSMinY(visible) + 60.0, width, height);
    _panel = [[NSWindow alloc] initWithContentRect:frame
        styleMask:(NSTitledWindowMask | NSClosableWindowMask | NSMiniaturizableWindowMask | NSResizableWindowMask)
        backing:NSBackingStoreBuffered defer:NO];
    [_panel setTitle:@"WMDiscord"];
    [_panel setReleasedWhenClosed:NO];
    [_panel setDelegate:(id)self];
    [_panel setMinSize:NSMakeSize(220.0, [WMPanelView contentHeightForRows:1] + 20.0)];
    [_panel setFrameAutosaveName:@"WMDiscordPanel"];
    [_panel setMiniwindowImage:WMApplicationIconImage()];
    _panelView = [[WMPanelView alloc] initWithFrame:[[_panel contentView] bounds]];
    [_panelView setAvatarCache:_avatarCache];
    [_panelView setClickThrough:_clickThrough];
    [_panel setContentView:_panelView];
}

- (void)_createOverlay
{
    _overlayView = [[WMGameOverlayView alloc] initWithFrame:NSMakeRect(0.0, 0.0, 200.0, 32.0)];
    [_overlayView setAvatarCache:_avatarCache];
    _overlay = [[NSWindow alloc] initWithContentRect:NSMakeRect(0.0, 0.0, 200.0, 32.0)
        styleMask:NSBorderlessWindowMask backing:NSBackingStoreBuffered defer:NO];
    [_overlay setTitle:@"WMDiscord Overlay"];
    [_overlay setReleasedWhenClosed:NO];
    [_overlay setOpaque:YES];
    [_overlay setHasShadow:NO];
    [_overlay setLevel:NSScreenSaverWindowLevel];
    [_overlay setContentView:_overlayView];
    /* Unmanaged by the window manager: it is never decorated, never focused,
       not on any one workspace, and EWMH stacking (fullscreen above "above")
       does not apply to it.  Must happen before the first map. */
    _overlayReady = WMX11MakeOverrideRedirect(_overlay);
    if (!_overlayReady) NSLog(@"[WMDiscord] Could not prepare the game overlay window; only the panel is available.");
}

- (void)_createAppIcon
{
    NSWindow *iconWindow = [NSApp iconWindow];
    if (!iconWindow) return;
    NSRect bounds = [[iconWindow contentView] bounds];
    if (bounds.size.width < 1.0) bounds = NSMakeRect(0.0, 0.0, 64.0, 64.0);
    _iconView = [[WMAppIconView alloc] initWithFrame:bounds];
    [iconWindow setContentView:_iconView];
}

static NSMenuItem *WMItem(NSString *title, SEL action, NSString *key, id target)
{
    NSMenuItem *item = [[[NSMenuItem alloc] initWithTitle:title action:action keyEquivalent:(key ? key : @"")] autorelease];
    [item setTarget:target];
    return item;
}

- (void)_installMenu
{
    NSMenu *menu = [[[NSMenu alloc] initWithTitle:@"WMDiscord"] autorelease];
    [menu addItem:WMItem(@"Show Panel", @selector(togglePanel:), @"p", self)];

    NSMenu *overlayMenu = [[[NSMenu alloc] initWithTitle:@"Game Overlay"] autorelease];
    NSArray *modes = [NSArray arrayWithObjects:
        [NSArray arrayWithObjects:@"Automatic (over games)", @"auto", nil],
        [NSArray arrayWithObjects:@"Always on Screen", @"always", nil],
        [NSArray arrayWithObjects:@"Off", @"never", nil], nil];
    for (NSArray *mode in modes) {
        NSMenuItem *item = WMItem([mode objectAtIndex:0], @selector(setOverlayModeFromMenu:), nil, self);
        [item setRepresentedObject:[mode objectAtIndex:1]];
        [overlayMenu addItem:item];
    }
    [overlayMenu addItem:[NSMenuItem separatorItem]];
    [overlayMenu addItem:WMItem(@"Show Only Speakers", @selector(toggleOnlySpeaking:), nil, self)];
    [overlayMenu addItem:WMItem(@"Hide For Now (Ctrl+Alt+I)", @selector(toggleOverlayNow:), nil, self)];
    NSMenu *cornerMenu = [[[NSMenu alloc] initWithTitle:@"Position"] autorelease];
    NSArray *corners = [NSArray arrayWithObjects:
        [NSArray arrayWithObjects:@"Top Left", @"top-left", nil], [NSArray arrayWithObjects:@"Top Right", @"top-right", nil],
        [NSArray arrayWithObjects:@"Bottom Left", @"bottom-left", nil],
        [NSArray arrayWithObjects:@"Bottom Right", @"bottom-right", nil], nil];
    for (NSArray *corner in corners) {
        NSMenuItem *item = WMItem([corner objectAtIndex:0], @selector(setOverlayCornerFromMenu:), nil, self);
        [item setRepresentedObject:[corner objectAtIndex:1]];
        [cornerMenu addItem:item];
    }
    NSMenuItem *cornerItem = WMItem(@"Position", NULL, nil, nil);
    [cornerItem setSubmenu:cornerMenu];
    [overlayMenu addItem:cornerItem];
    NSMenuItem *overlayItem = WMItem(@"Game Overlay", NULL, nil, nil);
    [overlayItem setSubmenu:overlayMenu];
    [menu addItem:overlayItem];

    NSMenu *panelMenu = [[[NSMenu alloc] initWithTitle:@"Panel"] autorelease];
    [panelMenu addItem:WMItem(@"Float Above Windows", @selector(togglePanelFloating:), nil, self)];
    [panelMenu addItem:WMItem(@"Click-Through (Ctrl+Alt+O)", @selector(toggleClickThrough:), nil, self)];
    NSMenuItem *panelItem = WMItem(@"Panel", NULL, nil, nil);
    [panelItem setSubmenu:panelMenu];
    [menu addItem:panelItem];

    NSMenu *discordMenu = [[[NSMenu alloc] initWithTitle:@"Discord"] autorelease];
    [discordMenu addItem:WMItem(@"Reconnect", @selector(reconnectDiscord:), @"r", self)];
    [discordMenu addItem:WMItem(@"Sign Out", @selector(signOutDiscord:), nil, self)];
    NSMenuItem *discordItem = WMItem(@"Discord", NULL, nil, nil);
    [discordItem setSubmenu:discordMenu];
    [menu addItem:discordItem];

    [menu addItem:WMItem(@"Hide", @selector(hide:), @"h", NSApp)];
    [menu addItem:WMItem(@"Quit", @selector(terminate:), @"q", NSApp)];
    [NSApp setMainMenu:menu];
}

- (BOOL)validateMenuItem:(NSMenuItem *)item
{
    SEL action = [item action];
    if (action == @selector(togglePanel:)) {
        [item setTitle:[_panel isVisible] ? @"Hide Panel" : @"Show Panel"];
    } else if (action == @selector(setOverlayModeFromMenu:)) {
        [item setState:[[item representedObject] isEqual:_overlayMode] ? NSOnState : NSOffState];
    } else if (action == @selector(setOverlayCornerFromMenu:)) {
        [item setState:[[item representedObject] isEqual:_overlayCorner] ? NSOnState : NSOffState];
    } else if (action == @selector(toggleOnlySpeaking:)) {
        [item setState:_onlySpeaking ? NSOnState : NSOffState];
    } else if (action == @selector(togglePanelFloating:)) {
        [item setState:_panelFloating ? NSOnState : NSOffState];
    } else if (action == @selector(toggleClickThrough:)) {
        [item setState:_clickThrough ? NSOnState : NSOffState];
        return WMX11HasShapeExtension();
    } else if (action == @selector(toggleOverlayNow:)) {
        [item setTitle:_overlayToggledOff ? @"Show Again (Ctrl+Alt+I)" : @"Hide For Now (Ctrl+Alt+I)"];
    } else if (action == @selector(reconnectDiscord:) || action == @selector(signOutDiscord:)) {
        return _rpcClient != nil;
    }
    return YES;
}

- (void)_startWatcher
{
    NSUserDefaults *defaults = [NSUserDefaults standardUserDefaults];
    NSArray *hotkeys = [NSArray arrayWithObjects:
        [NSArray arrayWithObjects:@"toggle-overlay", [defaults stringForKey:kHotkeyOverlay] ?: @"", nil],
        [NSArray arrayWithObjects:@"toggle-clickthrough", [defaults stringForKey:kHotkeyClickThrough] ?: @"", nil],
        [NSArray arrayWithObjects:@"toggle-panel", [defaults stringForKey:kHotkeyPanel] ?: @"", nil], nil];
    NSArray *games = [defaults arrayForKey:kGameClasses];
    NSArray *ignore = [defaults arrayForKey:kIgnoreClasses];
    _watcher = [[WMX11Watcher alloc] initWithDelegate:self hotkeys:hotkeys
        gamePatterns:games ignorePatterns:ignore fullscreenIsGame:[defaults boolForKey:kFullscreenIsGame]];
    Window own[2] = {WMX11WindowForNSWindow(_panel), WMX11WindowForNSWindow(_overlay)};
    [_watcher setOwnWindows:own count:2];
    if (![_watcher start]) NSLog(@"[WMDiscord] Could not start the X11 watcher thread.");
}

- (void)_startDiscord
{
    NSUserDefaults *defaults = [NSUserDefaults standardUserDefaults];
    NSString *auth = WMOption(@"auth") ?: WMEnv("WMDISCORD_AUTH") ?: [defaults stringForKey:kAuth];
    NSString *clientID = WMEnv("WMDISCORD_CLIENT_ID");
    /* Compatibility: a client ID in the environment without an explicit mode
       means the 0.3 setup (your own application). */
    if (!WMOption(@"auth") && !WMEnv("WMDISCORD_AUTH") && clientID && ![clientID isEqualToString:WM_STREAMKIT_CLIENT_ID])
        auth = @"app";
    NSString *transport = WMOption(@"transport") ?: WMEnv("WMDISCORD_TRANSPORT") ?: [defaults stringForKey:kTransport];
    WMRPCTransportKind kind = [transport isEqualToString:@"ipc"] ? WMRPCTransportIPC :
        ([transport isEqualToString:@"ws"] || [transport isEqualToString:@"websocket"] ? WMRPCTransportWebSocket : WMRPCTransportAuto);
    BOOL appMode = [auth isEqualToString:@"app"];
    NSLog(@"[WMDiscord] Discord sign-in: %@ mode, transport %@.", appMode ? @"own application" : @"StreamKit", transport);
    _rpcClient = [[WMRPCClient alloc] initWithAuthMode:(appMode ? WMRPCAuthApp : WMRPCAuthStreamKit)
        transport:kind applicationID:clientID clientSecret:WMEnv("WMDISCORD_CLIENT_SECRET")
        redirectURI:WMEnv("WMDISCORD_REDIRECT_URI") delegate:self];
    if ([WMCommandLineOptions objectForKey:@"sign-out"]) [_rpcClient forgetAuthorization];
    [_voiceModel setStatus:@"Looking for Discord"];
    [_rpcClient start];
}

- (void)_startDemo
{
    [_voiceModel setStatus:@"Demo mode — simulated voice data"];
    [_voiceModel setSelfUserID:@"demo-01"];
    NSArray *names = [NSArray arrayWithObjects:@"Sky", @"月の騎士", @"Александр", @"Mika 🎮",
        @"꧁ঔৣ☬RĪØT☬ঔৣ꧂", @"ليلى", @"별빛", @"BuildBot", nil];
    NSMutableArray *states = [NSMutableArray array];
    for (NSUInteger i = 0; i < [names count]; i++) {
        NSString *uid = [NSString stringWithFormat:@"demo-%02lu", (unsigned long)(i + 1)];
        NSDictionary *user = [NSDictionary dictionaryWithObjectsAndKeys:uid, @"id",
            [names objectAtIndex:i], @"username", [NSNumber numberWithBool:(i == 7)], @"bot", nil];
        NSDictionary *voice = [NSDictionary dictionaryWithObjectsAndKeys:
            [NSNumber numberWithBool:(i == 3)], @"self_mute", [NSNumber numberWithBool:(i == 6)], @"self_deaf", nil];
        [states addObject:[NSDictionary dictionaryWithObjectsAndKeys:user, @"user", voice, @"voice_state", nil]];
    }
    [_voiceModel applyChannelSnapshot:[NSDictionary dictionaryWithObjectsAndKeys:
        @"demo-channel", @"id", @"Test server / General", @"name", states, @"voice_states", nil]];
    _connected = YES;
    _demoTimer = [[NSTimer scheduledTimerWithTimeInterval:1.25 target:self
        selector:@selector(_tickDemo:) userInfo:nil repeats:YES] retain];
    [self _tickDemo:nil];
}

- (void)_tickDemo:(NSTimer *)timer
{
    (void)timer;
    NSArray *people = [_voiceModel participantSnapshots];
    for (NSDictionary *person in people)
        [_voiceModel applyEvent:@"SPEAKING_STOP" data:[NSDictionary dictionaryWithObject:[person objectForKey:@"id"] forKey:@"user_id"]];
    if ([people count]) {
        /* One or two people talking at a time, like a real call. */
        NSUInteger a = (_demoTick * 3) % [people count], b = (_demoTick * 5 + 1) % [people count];
        [_voiceModel applyEvent:@"SPEAKING_START" data:[NSDictionary dictionaryWithObject:[[people objectAtIndex:a] objectForKey:@"id"] forKey:@"user_id"]];
        if (_demoTick % 2) [_voiceModel applyEvent:@"SPEAKING_START" data:[NSDictionary dictionaryWithObject:[[people objectAtIndex:b] objectForKey:@"id"] forKey:@"user_id"]];
    }
    _demoTick++;
    [self _refresh];
}

/* ---- State -> UI ---- */

- (void)_setPanelVisible:(BOOL)visible
{
    if (visible) {
        [_panel orderFrontRegardless];
        [self performSelector:@selector(_applyPanelFloating) withObject:nil afterDelay:0.3];
        if (_clickThrough) WMX11SetInputPassThrough(_panel, YES);
    } else {
        [_panel orderOut:nil];
    }
}

- (void)_applyPanelFloating
{
    [_panel setLevel:_panelFloating ? NSFloatingWindowLevel : NSNormalWindowLevel];
    if ([_panel isVisible]) WMX11SetPanelState(_panel, _panelFloating, _panelFloating);
}

- (void)_refresh
{
    NSArray *people = [_voiceModel participantSnapshots];
    BOOL inVoice = [_voiceModel isInVoice];
    [_panelView setStatus:[_voiceModel status] channel:[_voiceModel channelName]];
    [_panelView setParticipants:people selfMuted:[_voiceModel isSelfMuted] selfDeafened:[_voiceModel isSelfDeafened]];
    NSString *verdict = [_foreground objectForKey:WMForegroundVerdictKey];
    BOOL ownFocus = [[_foreground objectForKey:WMForegroundClassKey] hasPrefix:@"WMDiscord/"];
    NSString *hint = @"";
    if ([[_foreground objectForKey:WMForegroundIsGameKey] boolValue]) hint = @"game detected";
    else if ([verdict isEqualToString:@"ignored"] && !ownFocus) hint = @"not a game (ignored)";
    [_panelView setFooterHint:hint];
    if (_hideUntilVoice) {
        if (inVoice && ![_panel isVisible]) [self _setPanelVisible:YES];
        else if (!inVoice && [_panel isVisible]) [self _setPanelVisible:NO];
    }
    [self _updateOverlay];
    WMIconState state = _needsAttention ? WMIconStateAttention :
        (inVoice ? WMIconStateInVoice : (_connected ? WMIconStateConnected : WMIconStateOffline));
    [_iconView setState:state count:[_voiceModel participantCount] speaking:([_voiceModel speakingCount] > 0)
        selfMuted:[_voiceModel isSelfMuted] selfDeafened:[_voiceModel isSelfDeafened] overlayActive:_overlayShown];
}

- (void)_updateOverlay
{
    if (!_overlayReady) return;
    BOOL gameFocused = [[_foreground objectForKey:WMForegroundIsGameKey] boolValue];
    BOOL wanted = [_voiceModel isInVoice] && !_overlayToggledOff &&
        ([_overlayMode isEqualToString:@"always"] || ([_overlayMode isEqualToString:@"auto"] && gameFocused));
    BOOL changed = [_overlayView setParticipants:[_voiceModel participantSnapshots] onlySpeaking:_onlySpeaking
        maxRows:_overlayMaxRows selfMuted:[_voiceModel isSelfMuted] selfDeafened:[_voiceModel isSelfDeafened]];
    if (wanted && ![_overlayView hasContent]) wanted = NO; /* only-speakers and nobody talking */

    if (!wanted) {
        if (_overlayShown) {
            [_watcher setKeepOnTopWindow:None];
            [_overlay orderOut:nil];
            _overlayShown = NO;
        }
        return;
    }

    /* Monitor of the focused window, in X coordinates (top-left origin). */
    NSArray *monitor = [_foreground objectForKey:WMForegroundMonitorKey];
    NSRect screen = [[NSScreen mainScreen] frame];
    CGFloat mx = 0.0, my = 0.0, mw = screen.size.width, mh = screen.size.height;
    if ([monitor count] == 4 && [[monitor objectAtIndex:2] doubleValue] > 0.0) {
        mx = [[monitor objectAtIndex:0] doubleValue]; my = [[monitor objectAtIndex:1] doubleValue];
        mw = [[monitor objectAtIndex:2] doubleValue]; mh = [[monitor objectAtIndex:3] doubleValue];
    }
    BOOL right = [_overlayCorner hasSuffix:@"right"], bottom = [_overlayCorner hasPrefix:@"bottom"];
    [_overlayView setAlignRight:right];
    NSSize size = [_overlayView preferredSize];
    CGFloat margin = 18.0;
    CGFloat xLeft = right ? mx + mw - size.width - margin : mx + margin;
    CGFloat xTop = bottom ? my + mh - size.height - margin - 40.0 : my + margin + 40.0;
    NSRect frame = NSMakeRect(xLeft, screen.size.height - xTop - size.height, size.width, size.height);
    BOOL moved = !NSEqualRects(frame, [_overlay frame]);
    if (moved) [_overlay setFrame:frame display:NO];
    if (moved || changed || !_overlayShown) {
        WMX11ShapePart parts[128];
        int count = [_overlayView shapeParts:parts max:128];
        WMX11SetBoundingShape(_overlay, parts, count);
        WMX11SetInputPassThrough(_overlay, YES);
        [_overlayView setNeedsDisplay:YES];
    }
    if (!_overlayShown) {
        [_overlay orderFrontRegardless];
        _overlayShown = YES;
        [_watcher setKeepOnTopWindow:WMX11WindowForNSWindow(_overlay)];
        NSLog(@"[WMDiscord] Game overlay shown (%@, %@).", _overlayMode,
            [_foreground objectForKey:WMForegroundClassKey] ?: @"no window");
    }
}

/* ---- Actions ---- */

- (void)togglePanel:(id)sender
{
    (void)sender;
    BOOL visible = ![_panel isVisible];
    [self _setPanelVisible:visible];
    [[NSUserDefaults standardUserDefaults] setBool:visible forKey:kPanelVisible];
}

- (BOOL)windowShouldClose:(id)window
{
    /* Closing the panel only hides it; the overlay keeps working. Quit from the menu. */
    if (window == _panel) {
        [self _setPanelVisible:NO];
        [[NSUserDefaults standardUserDefaults] setBool:NO forKey:kPanelVisible];
        return NO;
    }
    return YES;
}

- (void)toggleOverlayNow:(id)sender
{
    (void)sender;
    _overlayToggledOff = !_overlayToggledOff;
    NSLog(@"[WMDiscord] Game overlay %@.", _overlayToggledOff ? @"hidden until toggled again" : @"enabled again");
    [self _refresh];
}

- (void)toggleClickThrough:(id)sender
{
    (void)sender;
    BOOL next = !_clickThrough;
    if (!WMX11SetInputPassThrough(_panel, next)) {
        NSLog(@"[WMDiscord] Click-through needs the X Shape extension 1.1, which this X server lacks.");
        return;
    }
    _clickThrough = next;
    [[NSUserDefaults standardUserDefaults] setBool:_clickThrough forKey:kClickThrough];
    [_panelView setClickThrough:_clickThrough];
    NSLog(@"[WMDiscord] Panel click-through %@.", _clickThrough ? @"on" : @"off");
}

- (void)toggleOnlySpeaking:(id)sender
{
    (void)sender;
    _onlySpeaking = !_onlySpeaking;
    [[NSUserDefaults standardUserDefaults] setBool:_onlySpeaking forKey:kOnlySpeaking];
    [self _refresh];
}

- (void)togglePanelFloating:(id)sender
{
    (void)sender;
    _panelFloating = !_panelFloating;
    [[NSUserDefaults standardUserDefaults] setBool:_panelFloating forKey:kPanelFloating];
    [self _applyPanelFloating];
}

- (void)setOverlayModeFromMenu:(id)sender
{
    NSString *mode = [sender representedObject];
    if (![mode isKindOfClass:[NSString class]]) return;
    [_overlayMode release]; _overlayMode = [mode copy];
    _overlayToggledOff = NO;
    [[NSUserDefaults standardUserDefaults] setObject:mode forKey:kOverlayMode];
    [self _refresh];
}

- (void)setOverlayCornerFromMenu:(id)sender
{
    NSString *corner = [sender representedObject];
    if (![corner isKindOfClass:[NSString class]]) return;
    [_overlayCorner release]; _overlayCorner = [corner copy];
    [[NSUserDefaults standardUserDefaults] setObject:corner forKey:kOverlayCorner];
    [self _refresh];
}

- (void)reconnectDiscord:(id)sender
{
    (void)sender;
    _needsAttention = NO;
    [_rpcClient reconnect];
}

- (void)signOutDiscord:(id)sender
{
    (void)sender;
    [_voiceModel reset];
    [_rpcClient forgetAuthorization];
    [self _refresh];
}

- (void)_checkControl:(NSTimer *)timer
{
    (void)timer;
    if (gToggleOverlay) { gToggleOverlay = 0; [self toggleOverlayNow:nil]; }
    if (gTogglePanel) { gTogglePanel = 0; [self togglePanel:nil]; }
    if (gReconnect) { gReconnect = 0; [self reconnectDiscord:nil]; }
    if (gQuit) { gQuit = 0; [NSApp terminate:nil]; }
}

/* ---- Delegates ---- */

- (void)x11WatcherHotkey:(NSString *)name
{
    if ([name isEqualToString:@"toggle-overlay"]) [self toggleOverlayNow:nil];
    else if ([name isEqualToString:@"toggle-clickthrough"]) [self toggleClickThrough:nil];
    else if ([name isEqualToString:@"toggle-panel"]) [self togglePanel:nil];
}

- (void)x11WatcherForegroundChanged:(NSDictionary *)info
{
    BOOL wasGame = [[_foreground objectForKey:WMForegroundIsGameKey] boolValue];
    [_foreground release];
    _foreground = [info retain];
    BOOL isGame = [[info objectForKey:WMForegroundIsGameKey] boolValue];
    if (isGame != wasGame)
        NSLog(@"[WMDiscord] Focused window %@: %@.", [info objectForKey:WMForegroundClassKey],
            isGame ? [NSString stringWithFormat:@"game (%@)", [info objectForKey:WMForegroundVerdictKey]] : @"not a game");
    [self _refresh];
}

- (void)avatarCacheDidLoadAvatarForKey:(NSString *)key
{
    (void)key;
    [_panelView setNeedsDisplay:YES];
    [_overlayView setNeedsDisplay:YES];
}

- (void)rpcClientDidChangeStatus:(NSString *)status
{
    _needsAttention = [status hasPrefix:@"Approve"] || [status hasPrefix:@"Discord declined"] ||
        [status hasPrefix:@"App mode"] || [status hasPrefix:@"Your app"];
    _connected = [status hasPrefix:@"Connected"];
    [_voiceModel setStatus:status];
    [self _refresh];
}

- (void)rpcClientDidAuthenticateUser:(NSDictionary *)user
{
    _needsAttention = NO;
    _connected = YES;
    [_voiceModel setSelfUserID:[user objectForKey:@"id"]];
    id name = [user objectForKey:@"global_name"];
    if (![name isKindOfClass:[NSString class]]) name = [user objectForKey:@"username"];
    NSLog(@"[WMDiscord] Signed in to Discord as %@.", [name isKindOfClass:[NSString class]] ? name : @"(unknown)");
}

- (void)rpcClientDidDisconnectWithReason:(NSString *)reason
{
    _connected = NO;
    [_voiceModel reset];
    [_voiceModel setStatus:reason];
    [self _refresh];
}

- (void)rpcClientDeliverEvent:(NSDictionary *)envelope
{
    NSString *event = [envelope objectForKey:@"event"];
    NSDictionary *data = [envelope objectForKey:@"data"];
    if ([event isEqualToString:@"VOICE_CHANNEL_DATA"]) {
        id channel = [data objectForKey:@"channel"];
        [_voiceModel applyChannelSnapshot:[channel isKindOfClass:[NSDictionary class]] ? channel : nil];
    } else {
        [_voiceModel applyEvent:event data:data];
    }
    [self _refresh];
}

/* ---- Shutdown ---- */

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)sender
{
    (void)sender;
    return NO;
}

- (void)applicationWillTerminate:(NSNotification *)notification
{
    (void)notification;
    [_demoTimer invalidate];
    [_controlTimer invalidate];
    [_watcher stop];
    [_rpcClient stop];
    [_avatarCache stop];
    [[NSUserDefaults standardUserDefaults] synchronize];
    if (WMPIDFilePath) unlink([WMPIDFilePath fileSystemRepresentation]);
}

- (void)dealloc
{
    [_demoTimer release]; [_controlTimer release];
    [_watcher release]; [_rpcClient release]; [_avatarCache release];
    [_panel release]; [_panelView release]; [_overlay release]; [_overlayView release];
    [_iconView release]; [_voiceModel release]; [_foreground release];
    [_overlayMode release]; [_overlayCorner release];
    [super dealloc];
}
@end
