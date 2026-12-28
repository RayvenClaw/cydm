// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <Arduino.h>

// Which CYD is this? Everything here bit-bangs the pins, so it must run before the display driver starts.
namespace board {
enum class Touch : uint8_t { XPT_OWN_BUS, XPT_SHARED_BUS, GT911, CST816, NONE };
enum class Controller : uint8_t { UNKNOWN, ILI9341, ST7789, ST7796 };
struct Info {
  Touch touch;
  uint8_t touchAddress;  // I2C only
  uint8_t backlight;
  Controller controller;  // UNKNOWN when the panel does not identify itself
  String registers;       // what it answered, as value/driven bits
};
Info detect();
const char* name(Touch t);
const char* name(Controller c);
}
