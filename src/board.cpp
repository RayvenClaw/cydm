// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "board.h"

#include <Arduino.h>
#include <Wire.h>

namespace board {
constexpr int SCK_ = 14, MOSI_ = 13, MISO_ = 12, CS_ = 15, DC_ = 2, TOUCH_CS = 33;

static void drive(int pin, int level) {
  pinMode(pin, OUTPUT);
  digitalWrite(pin, level);
}

static uint8_t transfer(int sck, int mosi, int miso, uint8_t v) {
  uint8_t r = 0;
  for (int i = 7; i >= 0; i--) {
    digitalWrite(mosi, v >> i & 1);
    delayMicroseconds(1);
    r = r << 1 | digitalRead(miso);  // before the rising edge: an ST7796 lets go of the line there
    digitalWrite(sck, 1);
    delayMicroseconds(1);
    digitalWrite(sck, 0);
  }
  return r;
}

// Reads 32 bits. `driven` has a 1 for every bit that ignores the pull resistor: panels release the
// line after their last bit, and boards that only wire the panel for writing never drive it.
static uint32_t readRegister(uint8_t cmd, uint32_t& driven) {
  uint32_t seen[2];
  for (int i = 0; i < 2; i++) {
    pinMode(MISO_, i ? INPUT_PULLUP : INPUT_PULLDOWN);
    delayMicroseconds(50);
    digitalWrite(CS_, 0);
    digitalWrite(DC_, 0);
    transfer(SCK_, MOSI_, MISO_, cmd);
    digitalWrite(DC_, 1);
    seen[i] = 0;
    for (int k = 0; k < 4; k++) seen[i] = seen[i] << 8 | transfer(SCK_, MOSI_, MISO_, 0);
    digitalWrite(CS_, 1);
  }
  driven = ~(seen[0] ^ seen[1]);
  return seen[0];
}

static Controller readController(Touch touch, String& raw) {
  drive(SCK_, 0);
  drive(MOSI_, 0);
  drive(DC_, 1);
  if (touch == Touch::XPT_OWN_BUS || touch == Touch::XPT_SHARED_BUS) drive(TOUCH_CS, 1);  // otherwise it is I2C data
  drive(CS_, 1);
  uint32_t drivenModel, drivenId, drivenStatus;
  uint32_t model = readRegister(0xD3, drivenModel), id = readRegister(0x04, drivenId), status = readRegister(0x09, drivenStatus);
  char line[80];
  snprintf(line, sizeof line, "D3=%08x/%08x 04=%08x/%08x 09=%08x/%08x", (unsigned)model, (unsigned)drivenModel, (unsigned)id, (unsigned)drivenId, (unsigned)status, (unsigned)drivenStatus);
  raw = line;
  auto has = [](uint32_t value, uint32_t driven, uint16_t want, int shift) { return (uint16_t)(value >> shift) == want && (uint16_t)(driven >> shift) == 0xFFFF; };
  // Where the answer starts depends on how many dummy bits the controller inserts.
  for (int shift : {0, 7, 8}) {
    if (has(model, drivenModel, 0x9341, shift)) return Controller::ILI9341;
    if (has(model, drivenModel, 0x7796, shift)) return Controller::ST7796;
  }
  for (int shift : {7, 8, 15, 16})
    if (has(id, drivenId, 0x8585, shift) || has(id, drivenId, 0x8552, shift) || has(id, drivenId, 0x81B3, shift)) return Controller::ST7789;
  // Many 2.8 inch boards have an ILI9341 with a blank ID. The live status register proves that it did answer.
  // Not assumed for other boards, where the controller could be another one with a blank ID.
  bool blank = !(id >> 7) && (drivenId >> 7) == 0x1FFFFFF, alive = (status & drivenStatus) != 0;
  if (touch == Touch::XPT_OWN_BUS && blank && alive) return Controller::ILI9341;
  return Controller::UNKNOWN;
}

// The XPT2046 has two temperature channels: always TEMP0 < TEMP1, touched or not.
static bool xptAnswers(int sck, int mosi, int miso) {
  drive(CS_, 1);
  drive(sck, 0);
  drive(mosi, 0);
  pinMode(miso, INPUT);
  drive(TOUCH_CS, 0);
  auto sample = [&](uint8_t cmd) {
    int v = 0;
    for (int i = 0; i < 2; i++) {  // the first conversion after switching the reference on is not settled
      transfer(sck, mosi, miso, cmd);
      v = transfer(sck, mosi, miso, 0) << 8;
      v = (v | transfer(sck, mosi, miso, 0)) >> 3 & 0xFFF;
    }
    return v;
  };
  int t0 = sample(0x87), t1 = sample(0xF7);
  sample(0x80);  // back to low power
  digitalWrite(TOUCH_CS, 1);
  return t0 > 300 && t1 > t0 + 50 && t1 < 2500;
}

Info detect() {
  Info b = {Touch::NONE, 0, 21, Controller::UNKNOWN, ""};
  if (xptAnswers(25, 32, 39)) {
    b.touch = Touch::XPT_OWN_BUS;
  } else if (xptAnswers(SCK_, MOSI_, MISO_)) {
    b.touch = Touch::XPT_SHARED_BUS;
    b.backlight = 27;
  } else {
    // The XPT2046 probes used the I2C pins as outputs. Let go of them before the reset ends.
    pinMode(32, INPUT_PULLUP);
    pinMode(33, INPUT_PULLUP);
    drive(25, 0);
    delay(20);
    digitalWrite(25, 1);
    Wire.begin(33, 32, 100000);
    // A CST816 sleeps and only answers for a moment after the reset, so keep asking.
    for (uint32_t start = millis(); b.touch == Touch::NONE && millis() - start < 400; delay(10)) {
      for (uint8_t a : {0x5D, 0x14, 0x15}) {
        Wire.beginTransmission(a);
        if (Wire.endTransmission()) continue;
        b.touch = a == 0x15 ? Touch::CST816 : Touch::GT911;
        b.touchAddress = a;
        b.backlight = 27;
        break;
      }
    }
    Wire.end();
  }
  b.controller = readController(b.touch, b.registers);
  return b;
}

const char* name(Touch t) {
  static const char* n[] = {"XPT2046 on its own bus", "XPT2046 on the display bus", "GT911", "CST816", "no touch chip"};
  return n[(int)t];
}

const char* name(Controller c) {
  static const char* n[] = {"unknown", "ILI9341", "ST7789", "ST7796"};
  return n[(int)c];
}
}
