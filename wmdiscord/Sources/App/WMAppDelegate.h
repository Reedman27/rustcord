// SPDX-License-Identifier: GPL-2.0-only
#ifndef WM_APP_DELEGATE_H
#define WM_APP_DELEGATE_H

#import <AppKit/AppKit.h>
#import "../Discord/WMRPCClient.h"
#import "../Models/WMVoiceModel.h"
#import "../Overlay/WMPanelView.h"
#import "../Overlay/WMGameOverlayView.h"
#import "../Overlay/WMAppIconView.h"
#import "../Overlay/WMAvatarCache.h"
#import "../Platform/WMX11Watcher.h"

/* Command-line options parsed by main(): keys are option names without "--". */
extern NSDictionary *WMCommandLineOptions;

@interface WMAppDelegate : NSObject <NSApplicationDelegate, WMRPCClientDelegate,
    WMAvatarCacheDelegate, WMX11WatcherDelegate>
{
    NSWindow *_panel;
    WMPanelView *_panelView;
    NSWindow *_overlay;
    WMGameOverlayView *_overlayView;
    WMAppIconView *_iconView;
    WMVoiceModel *_voiceModel;
    WMRPCClient *_rpcClient;
    WMAvatarCache *_avatarCache;
    WMX11Watcher *_watcher;
    NSTimer *_demoTimer;
    NSTimer *_controlTimer;
    NSDictionary *_foreground;
    NSString *_overlayMode;      /* auto | always | never */
    NSString *_overlayCorner;    /* top-left | top-right | bottom-left | bottom-right */
    BOOL _demoMode;
    BOOL _hideUntilVoice;
    BOOL _clickThrough;
    BOOL _onlySpeaking;
    BOOL _panelFloating;
    BOOL _overlayToggledOff;     /* hotkey "hide it for now" */
    BOOL _overlayShown;
    BOOL _overlayReady;
    BOOL _needsAttention;
    BOOL _connected;
    NSUInteger _overlayMaxRows;
    NSUInteger _demoTick;
}
- (void)togglePanel:(id)sender;
- (void)toggleOverlayNow:(id)sender;
- (void)toggleClickThrough:(id)sender;
- (void)toggleOnlySpeaking:(id)sender;
- (void)togglePanelFloating:(id)sender;
- (void)setOverlayModeFromMenu:(id)sender;
- (void)setOverlayCornerFromMenu:(id)sender;
- (void)reconnectDiscord:(id)sender;
- (void)signOutDiscord:(id)sender;
@end

#endif
