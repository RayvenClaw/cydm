// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include "app.h"

// Everything on the display that is not a plugin: status bar, launcher, settings, Wi-Fi.
namespace shell {
constexpr int BAR = 28;
// The dark theme of github.com/RayvenClaw/whitepaper (GPL-3.0-only).
constexpr uint32_t BG = 0x121311, TOP = 0x0D0E0C, TILE = 0x222420, LINE = 0x3E413B, INK = 0xECEBE6, MUTED = 0xA4A198,
                   ACCENT = 0x4FB5AD, GOOD = 0x6FCF8F, WARN = 0xE0B35A, BAD = 0xEF8A8F;
// LVGL draws a widget again even if it is given the text or color it already has.
void setText(lv_obj_t* label, const char* text);
bool paint(lv_obj_t* o, lv_style_prop_t prop, uint32_t color, lv_style_selector_t part = 0);  // true if it changed
void surface(lv_obj_t* o, uint32_t color);  // the look of everything that stands out from the background
const lv_font_t* font(int size);
void begin();
void loop();
lv_obj_t* page(const char* title);  // empties the content area and returns it
void home();
void settings();
void wifi();
void error(const String& name, const String& text, int minutes);  // until it starts again
void message(const char* text);
void installing(int percent = -1);  // draws at once, the caller blocks the main loop
void toast(const char* text);
void connect(const String& ssid, const String& pass);
void requestCalibration();
bool reachable();  // connected, or there is no network to connect to
}
