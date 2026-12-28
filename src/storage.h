// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <FS.h>

// Where plugins and their settings are kept: a micro SD card if there is one, otherwise the flash of the display.
// Call with AppLock.
namespace storage {
void begin();
fs::FS& fs();
fs::FS& internal();
bool card();
bool ready();  // false if there is a card but it cannot be read right now
uint64_t cardSize();
size_t limit();  // largest plugin in bytes

enum Change { NONE, MOVED, UNFORMATTED };
Change poll();  // notices a card that was inserted or taken out
bool format();  // erases the card; takes up to a minute
void reject();  // uses the flash until the card is taken out
}
