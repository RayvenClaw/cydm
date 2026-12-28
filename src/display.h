// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <functional>
#include "app.h"

namespace display {
void begin();
int width();
int height();
uint32_t frame();  // changes with everything drawn
const String& description();
void setBrightness(int v);
void idle(int minutes);  // dims after that long without a touch
void setFlip(bool flip);
void setInvert(bool invert);
void calibrate();
void forgetPanel();  // the next start detects the panel again
void tap(int x, int y);
// Redraws the whole screen and hands each strip (full width, top to bottom) to sink.
void capture(const std::function<void(const uint8_t*, size_t)>& sink);
}
