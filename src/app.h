// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#pragma once
#include <Arduino.h>
#include <lvgl.h>
#include <functional>
#include <vector>

// LVGL, Lua and the plugin list are single-threaded. The main loop and every
// web handler take this lock before touching any of them.
struct AppLock {
  explicit AppLock(uint32_t ms = portMAX_DELAY);
  ~AppLock();
  bool ok;
};

struct DeviceConfig {
  int brightness;
  int dim;  // minutes without a touch, 0 = never
  bool flip, invert;
  String tz, name;
  String autostart;  // plugin to start with, empty = the one that was on screen last
};
extern DeviceConfig device;
void loadDevice();
void saveDevice();
String setName(String name);  // returns what is wrong with it
void applyDevice();

const String& webPassword();
const String& deviceId();  // MAC address, 12 hex digits
String hex(const uint8_t* p, size_t n);
// Assigning an empty String keeps the memory of the old text.
inline void release(String& s) { String gone(std::move(s)); }
String sha256Hex(const char* data, size_t n);
void restartSoon();
bool onProbation();  // a new version that may still go back to the previous one
const char* restartReason();
// ESP.getFreeHeap() also counts instruction memory, which cannot hold data.
size_t freeMemory();
// The least freeMemory() has seen. ESP-IDF adds up the low points of separate regions, which were never low together.
size_t lowestMemory();

// Suspends the watchdog of the main loop while the display waits for a person.
struct Unwatched {
  Unwatched();
  ~Unwatched();
};

void logLine(const char* fmt, ...) __attribute__((format(printf, 1, 2)));
void logSince(uint32_t n, const std::function<void(const char*)>& each);
uint32_t logNext();
