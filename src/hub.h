// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include "app.h"

// Outgoing connection to a CYD-M Hub, which then manages this display through the same API as the web GUI.
namespace hub {
void begin();
void loop();                           // call without AppLock
String configure(const String& url);   // empty = no hub; returns an error text or ""
String pull(const String& path);       // installs firmware offered by the hub
const String& url();
String status();
bool reachable();  // false while a version the hub installed has not reached it
void confirmed();  // this version stays
}
