// Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
// SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
#include "storage.h"

#include <LittleFS.h>
#include <SD.h>
#include <SPI.h>
#include <driver/gpio.h>
#include <ff.h>
#include <sd_diskio.h>
#include <memory>
#include "app.h"

namespace storage {
// The same on every supported board, and a bus of its own: the display uses HSPI, a separate touch chip is bit-banged.
constexpr int CS_ = 5, SCK_ = 18, MISO_ = 19, MOSI_ = 23, SPEED = 20000000;
static SPIClass spi(VSPI);
static uint64_t size;   // of the card in use, 0 = none
static bool mounted;    // only while it is needed: that takes 10 KB
static uint32_t usedAt;
static bool rejected;  // this card does not work; do not try it again every few seconds

fs::FS& internal() { return LittleFS; }
bool card() { return size; }
uint64_t cardSize() { return size; }
size_t limit() { return (size ? 128 : 32) * 1024; }

static bool attach() {
  usedAt = millis();
  // One open file at a time: each one allowed here takes another 4 KB.
  return mounted = mounted || SD.begin(CS_, spi, SPEED, "/sd", 1);
}

bool ready() { return !size || attach(); }
fs::FS& fs() {
  ready();  // if not, opening files fails, and poll() finds out why
  return size ? (fs::FS&)SD : LittleFS;
}

static void release() {
  SD.end();
  mounted = false;
}

// The slot has no switch, so ask: every card answers a reset with "idle". Takes less than 1 ms without one.
static bool present() {
  static const uint8_t reset[] = {0x40, 0, 0, 0, 0, 0x95};
  spi.beginTransaction(SPISettings(400000, MSBFIRST, SPI_MODE0));
  digitalWrite(CS_, HIGH);
  for (int i = 0; i < 10; i++) spi.transfer(0xFF);
  digitalWrite(CS_, LOW);
  spi.writeBytes(reset, sizeof reset);
  uint8_t r = 0xFF;
  for (int i = 0; i < 8 && r & 0x80; i++) r = spi.transfer(0xFF);
  digitalWrite(CS_, HIGH);
  spi.transfer(0xFF);
  spi.endTransaction();
  return r == 1;
}

// Calls `work` with the drive name of the card while nothing is mounted. SD.begin() does not say why it failed.
template <class F>
static FRESULT raw(F work) {
  uint8_t n = sdcard_init(CS_, &spi, SPEED);
  if (n == 0xFF) return FR_NOT_READY;
  const char drive[] = {(char)('0' + n), ':', 0};
  FRESULT r = work(drive);
  sdcard_uninit(n);
  return r;
}

static FRESULT check() {
  std::unique_ptr<FATFS> f(new (std::nothrow) FATFS());
  if (!f) return FR_NOT_ENOUGH_CORE;
  return raw([&](const char* drive) {
    FRESULT r = f_mount(f.get(), drive, 1);
    f_mount(nullptr, drive, 0);
    return r;
  });
}

static Change mount() {
  if (attach()) {
    size = SD.cardSize();
    logLine("SD card with %u MB found", (unsigned)(size >> 20));
    return MOVED;
  }
  // Formatting destroys everything, so a read error must not be taken for a missing file system. It has to say so twice.
  FRESULT r = check();
  if (r == FR_NO_FILESYSTEM && check() == FR_NO_FILESYSTEM) return UNFORMATTED;
  if (r == FR_OK || r == FR_NOT_ENOUGH_CORE) return NONE;  // only short of memory; poll() tries again
  logLine("The SD card cannot be used (error %d)", (int)r);
  rejected = true;
  return NONE;
}

void begin() {
  if (!LittleFS.begin(true)) logLine("Storage could not be mounted");
  pinMode(CS_, OUTPUT);
  digitalWrite(CS_, HIGH);
  spi.begin(SCK_, MISO_, MOSI_, -1);
  gpio_pullup_en((gpio_num_t)MISO_);  // an empty slot leaves it floating
  if (present()) mount();             // a card that needs formatting has to wait for poll()
}

Change poll() {
  static uint32_t last;
  if (mounted && millis() - usedAt > 2000) release();
  if (mounted || millis() - last < 5000) return NONE;
  last = millis();
  if (size) {
    // ponytail: a card exchanged for another one within 5 s is not noticed; compare the volume's number if that matters.
    if (present() || present()) return NONE;
    logLine("The SD card is gone");
    size = 0;
    return MOVED;
  }
  if (!present()) return rejected = false, NONE;
  return rejected ? NONE : mount();
}

bool format() {
  constexpr size_t WORK = 16 * 1024;  // written in one go; with single sectors this would take minutes
  std::unique_ptr<uint8_t[]> work(new (std::nothrow) uint8_t[WORK]);
  FRESULT r = !work ? FR_NOT_ENOUGH_CORE : raw([&](const char* drive) {
    std::unique_ptr<FATFS> f(new (std::nothrow) FATFS());
    if (!f) return FR_NOT_ENOUGH_CORE;
    f_mount(f.get(), drive, 1);  // initialises the card; there is nothing to mount
    uint32_t gb = sdcard_num_sectors(drive[0] - '0') >> 21;
    // Large clusters keep the table small that has to be written, and later searched.
    FRESULT r = f_mkfs(drive, FM_ANY, gb >= 32 ? 65536 : gb >= 8 ? 32768 : 0, work.get(), WORK);
    f_mount(nullptr, drive, 0);
    return r;
  });
  work.reset();
  if (r == FR_OK && mount() == MOVED) return true;
  logLine("The SD card could not be formatted (error %d)", (int)r);
  rejected = true;
  return false;
}

void reject() {
  release();
  size = 0;
  rejected = true;
}
}
