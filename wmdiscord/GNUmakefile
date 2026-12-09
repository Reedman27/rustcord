# SPDX-License-Identifier: GPL-2.0-only
GNUSTEP_MAKEFILES ?= $(shell gnustep-config --variable=GNUSTEP_MAKEFILES 2>/dev/null)
include $(GNUSTEP_MAKEFILES)/common.make

APP_NAME = WMDiscord
VERSION = 0.4.0

WMDiscord_OBJC_FILES = \
    Sources/main.m \
    Sources/Utilities/WMCurlRuntime.m \
    Sources/App/WMAppDelegate.m \
    Sources/Discord/WMRPCTransport.m \
    Sources/Discord/WMRPCClient.m \
    Sources/Discord/WMOAuthStore.m \
    Sources/Models/WMParticipant.m \
    Sources/Models/WMVoiceModel.m \
    Sources/Overlay/WMDrawing.m \
    Sources/Overlay/WMPanelView.m \
    Sources/Overlay/WMGameOverlayView.m \
    Sources/Overlay/WMAppIconView.m \
    Sources/Overlay/WMAvatarCache.m \
    Sources/Platform/WMX11.m \
    Sources/Platform/WMX11Watcher.m

WMDiscord_C_FILES = \
    Sources/Platform/WMGameDetect.c

WMDiscord_RESOURCE_FILES = packaging/wmdiscord.desktop

ADDITIONAL_OBJCFLAGS += -std=gnu11 -Wall -Wextra -Wformat=2 -Wno-unused-parameter -Wno-expansion-to-defined \
    -Werror=implicit-function-declaration -Werror=return-type -pthread
ADDITIONAL_CFLAGS += -std=gnu11 -Wall -Wextra -pthread
ADDITIONAL_GUI_LIBS += -lX11 -lXext -lXrandr -lcurl -pthread

include $(GNUSTEP_MAKEFILES)/application.make

check::
	./scripts/test.sh
